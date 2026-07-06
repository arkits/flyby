import type {
  AppMode,
  CameraMode,
  CameraPose,
  DynamicActorSnapshot,
  Field,
  GpuField,
  MapEnvironment,
  PosAtt,
  SimulatorSpawnMode,
  VehicleCommand,
  VehicleKind,
  VehicleSpec,
  VehicleState,
  WorldSnapshot,
} from "./types";
import { downloadFrame } from "./input";
import { Renderer } from "./renderer";
import { updateVehicleCamera } from "./sim/camera";
import { GameHudView } from "./sim/hud";
import { DebugInputController, GameplayInputController } from "./sim/input";
import { stepAircraftPhysics, type PhysicsWorld } from "./sim/physics/aircraft-physics";
import { stepCarPhysics } from "./sim/physics/car-physics";
import { lerpAngle16, lerpVec3 } from "./sim/physics/physics-math";
import { createInitialVehicleState } from "./sim/scenario";
import { fallbackAsset, type ModelAsset, resolveVehicleSpec } from "./sim/vehicle-registry";
import { WorldQueryService } from "./world-query";

const FIXED_STEP = 1 / 120;

export interface GameRuntimeOptions {
  appMode: Exclude<AppMode, "scriptedFlyby">;
  renderer: Renderer;
  canvas: HTMLCanvasElement;
  hudRoot: HTMLDivElement;
  helpOverlay: HTMLDivElement;
  environment: MapEnvironment;
  field: Field;
  gpuField: GpuField;
  initialAltitude: number;
  spawnMode: SimulatorSpawnMode;
  selectedAircraftFile: string | null;
  modelsByFile: Map<string, ModelAsset>;
}

function posAttFromState(state: VehicleState): PosAtt {
  return {
    p: { ...state.position },
    a: { ...state.attitude },
  };
}

function emptySmokeGeometry(): { lit: Float32Array; lines: Float32Array } {
  return {
    lit: new Float32Array(0),
    lines: new Float32Array(0),
  };
}

// Sustained-cruise command applied to non-player actors each fixed step. Aircraft hold a
// steady partial throttle with no control input; cars simply idle since traffic driving
// behavior is out of scope for this task (spec/scenario wiring comes later).
function neutralCommand(kind: VehicleKind): VehicleCommand {
  return {
    throttle: kind === "aircraft" ? 0.6 : 0,
    brake: 0,
    steer: 0,
    pitch: 0,
    roll: 0,
    yaw: 0,
    handbrake: 0,
    boost: 0,
    reset: false,
  };
}

export interface SimActor {
  vehicle: VehicleState;
  previousPose: PosAtt;
  snapshot: DynamicActorSnapshot;
}

function makeActor(spec: VehicleSpec, asset: ModelAsset, vehicle: VehicleState): SimActor {
  const pose = posAttFromState(vehicle);
  return {
    vehicle,
    previousPose: pose,
    snapshot: {
      key: spec.key,
      kind: spec.kind,
      gpuModel: asset.gpu,
      transform: pose,
    },
  };
}

export class GameRuntime {
  private readonly options: GameRuntimeOptions;

  private readonly worldQuery: WorldQueryService;

  private readonly gameplayInput: GameplayInputController;

  private readonly debugInput: DebugInputController;

  private readonly spec: VehicleSpec;

  private readonly asset: ModelAsset;

  // actors[0] is always the player: input-driven, and the one the camera/HUD/reset follow.
  // Additional actors (added via addTrafficActor) are stepped with a neutral command.
  private actors: SimActor[];

  private cameraMode: CameraMode = "chase";

  private cameraPose: CameraPose;

  private paused = false;

  private accumulator = 0;

  private lastTime = 0;

  private readonly hudView: GameHudView;

  constructor(options: GameRuntimeOptions) {
    this.options = options;
    this.worldQuery = new WorldQueryService(options.field);
    this.gameplayInput = new GameplayInputController();
    this.debugInput = new DebugInputController(options.canvas);
    this.spec = resolveVehicleSpec(options.appMode, options.selectedAircraftFile);
    this.asset = fallbackAsset(this.spec, options.modelsByFile);
    const vehicle = createInitialVehicleState({
      spec: this.spec,
      initialAltitude: options.initialAltitude,
      spawnMode: options.spawnMode,
      worldQuery: this.worldQuery,
    });
    this.actors = [makeActor(this.spec, this.asset, vehicle)];
    this.cameraPose = {
      posAtt: posAttFromState(vehicle),
      target: { ...vehicle.position },
      distance: this.spec.camera.chaseDistance,
      zoom: 1,
    };
    this.options.hudRoot.className = "game-console";
    this.hudView = new GameHudView(this.options.hudRoot);
    this.options.helpOverlay.textContent =
      "P pause  C camera  drag trim  wheel zoom  R reset  T capture";
    this.options.helpOverlay.classList.add("is-visible");
  }

  start(): void {
    requestAnimationFrame(this.mainLoop);
  }

  private readonly mainLoop = (timestamp: number): void => {
    if (this.lastTime === 0) {
      this.lastTime = timestamp;
    }

    const frameDt = Math.min(0.1, (timestamp - this.lastTime) / 1000);
    this.lastTime = timestamp;
    this.processDebugInput();

    if (!this.paused) {
      this.accumulator += frameDt;
      while (this.accumulator >= FIXED_STEP) {
        for (const actor of this.actors) {
          actor.previousPose = posAttFromState(actor.vehicle);
        }
        this.step(FIXED_STEP);
        this.accumulator -= FIXED_STEP;
      }
    }

    this.render(this.accumulator / FIXED_STEP);
    requestAnimationFrame(this.mainLoop);
  };

  private processDebugInput(): void {
    if (this.debugInput.consumePauseToggle()) {
      this.paused = !this.paused;
    }
    if (this.debugInput.consumeScreenshot()) {
      downloadFrame(this.options.canvas);
    }
    if (this.debugInput.consumeCycleCamera()) {
      this.cameraMode =
        this.cameraMode === "chase" ? "orbit" : this.cameraMode === "orbit" ? "cockpit" : "chase";
    }
    if (this.debugInput.consumeResetVehicle()) {
      this.debugInput.resetCameraTrim();
      const player = this.actors[0];
      player.vehicle = createInitialVehicleState({
        spec: this.spec,
        initialAltitude: this.options.initialAltitude,
        spawnMode: this.options.spawnMode,
        worldQuery: this.worldQuery,
      });
      player.previousPose = posAttFromState(player.vehicle);
    }
  }

  // Builds a fresh PhysicsWorld bound to the given actor's vehicle so isOnRunway resolves
  // heading against the actor currently being stepped, not just the player.
  private makePhysicsWorld(vehicle: VehicleState): PhysicsWorld {
    return {
      sampleGround: (point) => this.worldQuery.sampleGround(point),
      resolveObstacle: (from, to) => this.worldQuery.raycastSegment(from, to, 28),
      constrainPointAboveGround: (point, clearance) =>
        this.worldQuery.constrainPointAboveGround(point, clearance),
      isOnRunway: (point) =>
        this.worldQuery.describeRunwayState(point, vehicle.attitude.h).runway !== null,
    };
  }

  private step(dt: number): void {
    this.actors.forEach((actor, index) => {
      const vehicle = actor.vehicle;
      if (vehicle.condition !== "crashed") {
        const command =
          index === 0
            ? this.gameplayInput.sample(vehicle.spec.kind)
            : neutralCommand(vehicle.spec.kind);
        const world = this.makePhysicsWorld(vehicle);
        if (vehicle.spec.kind === "aircraft") {
          stepAircraftPhysics(vehicle, command, dt, world);
        } else {
          stepCarPhysics(vehicle, command, dt, world);
        }
      }
    });

    const player = this.actors[0].vehicle;
    this.cameraPose = updateVehicleCamera({
      cameraMode: this.cameraMode,
      cameraPose: this.cameraPose,
      vehiclePose: posAttFromState(player),
      vehicleVelocity: player.linearVelocity,
      vehicleSpec: player.spec,
      debugTrim: this.debugInput.cameraTrim,
      worldQuery: this.worldQuery,
      dt,
    });
  }

  private interpolatedTransform(alpha: number, actor: SimActor): PosAtt {
    const current = posAttFromState(actor.vehicle);
    return {
      p: lerpVec3(actor.previousPose.p, current.p, alpha),
      a: {
        h: Math.round(lerpAngle16(actor.previousPose.a.h, current.a.h, alpha)),
        p: Math.round(lerpAngle16(actor.previousPose.a.p, current.a.p, alpha)),
        b: Math.round(lerpAngle16(actor.previousPose.a.b, current.a.b, alpha)),
      },
    };
  }

  private buildSnapshot(alpha: number): WorldSnapshot {
    for (const actor of this.actors) {
      actor.snapshot.transform = this.interpolatedTransform(alpha, actor);
    }
    return {
      camera: this.cameraPose.posAtt,
      cameraZoom: this.cameraPose.zoom,
      environment: this.options.environment,
      gpuField: this.options.gpuField,
      dynamicActors: this.actors.map((actor) => actor.snapshot),
      smokeGeometry: emptySmokeGeometry(),
      vaporGeometry: emptySmokeGeometry(),
    };
  }

  private render(alpha: number): void {
    this.options.renderer.render(this.buildSnapshot(alpha));
    const player = this.actors[0].vehicle;
    this.hudView.update({
      vehicle: player,
      cameraMode: this.cameraMode,
      paused: this.paused,
      spawnMode: this.options.spawnMode,
      aircraftName: this.spec.label,
      cameraDistance: this.cameraPose.distance,
      runwayState: this.worldQuery.describeRunwayState(player.position, player.attitude.h),
    });
  }

  // Appends a non-player actor stepped with a neutral (sustained-cruise) command each fixed
  // step. No UI wiring yet — this proves the runtime is multi-actor for later scenario/spec
  // phases (spec/11+) that will spawn traffic.
  addTrafficActor(spec: VehicleSpec, asset: ModelAsset, state: VehicleState): void {
    this.actors.push(makeActor(spec, asset, state));
  }
}
