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

export class GameRuntime {
  private readonly options: GameRuntimeOptions;

  private readonly worldQuery: WorldQueryService;

  private readonly gameplayInput: GameplayInputController;

  private readonly debugInput: DebugInputController;

  private readonly spec: VehicleSpec;

  private readonly asset: ModelAsset;

  private readonly actor: DynamicActorSnapshot;

  private vehicle: VehicleState;

  private previousPose: PosAtt;

  private cameraMode: CameraMode = "chase";

  private cameraPose: CameraPose;

  private paused = false;

  private accumulator = 0;

  private lastTime = 0;

  private readonly hudView: GameHudView;

  private readonly physicsWorld: PhysicsWorld;

  constructor(options: GameRuntimeOptions) {
    this.options = options;
    this.worldQuery = new WorldQueryService(options.field);
    this.physicsWorld = {
      sampleGround: (point) => this.worldQuery.sampleGround(point),
      resolveObstacle: (from, to) => this.worldQuery.raycastSegment(from, to, 28),
      constrainPointAboveGround: (point, clearance) =>
        this.worldQuery.constrainPointAboveGround(point, clearance),
      isOnRunway: (point) =>
        this.worldQuery.describeRunwayState(point, this.vehicle.attitude.h).runway !== null,
    };
    this.gameplayInput = new GameplayInputController();
    this.debugInput = new DebugInputController(options.canvas);
    this.spec = resolveVehicleSpec(options.appMode, options.selectedAircraftFile);
    this.asset = fallbackAsset(this.spec, options.modelsByFile);
    this.vehicle = createInitialVehicleState({
      spec: this.spec,
      initialAltitude: options.initialAltitude,
      spawnMode: options.spawnMode,
      worldQuery: this.worldQuery,
    });
    this.previousPose = posAttFromState(this.vehicle);
    this.cameraPose = {
      posAtt: posAttFromState(this.vehicle),
      target: { ...this.vehicle.position },
      distance: this.spec.camera.chaseDistance,
      zoom: 1,
    };
    this.actor = {
      key: this.spec.key,
      kind: this.spec.kind,
      gpuModel: this.asset.gpu,
      transform: posAttFromState(this.vehicle),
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
        this.previousPose = posAttFromState(this.vehicle);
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
      this.vehicle = createInitialVehicleState({
        spec: this.spec,
        initialAltitude: this.options.initialAltitude,
        spawnMode: this.options.spawnMode,
        worldQuery: this.worldQuery,
      });
      this.previousPose = posAttFromState(this.vehicle);
    }
  }

  private step(dt: number): void {
    if (this.vehicle.condition !== "crashed") {
      const command = this.gameplayInput.sample(this.vehicle.spec.kind);
      if (this.vehicle.spec.kind === "aircraft") {
        stepAircraftPhysics(this.vehicle, command, dt, this.physicsWorld);
      } else {
        stepCarPhysics(this.vehicle, command, dt, this.physicsWorld);
      }
    }
    this.cameraPose = updateVehicleCamera({
      cameraMode: this.cameraMode,
      cameraPose: this.cameraPose,
      vehiclePose: posAttFromState(this.vehicle),
      vehicleVelocity: this.vehicle.linearVelocity,
      vehicleSpec: this.vehicle.spec,
      debugTrim: this.debugInput.cameraTrim,
      worldQuery: this.worldQuery,
      dt,
    });
  }

  private interpolatedTransform(alpha: number): PosAtt {
    const current = posAttFromState(this.vehicle);
    return {
      p: lerpVec3(this.previousPose.p, current.p, alpha),
      a: {
        h: Math.round(lerpAngle16(this.previousPose.a.h, current.a.h, alpha)),
        p: Math.round(lerpAngle16(this.previousPose.a.p, current.a.p, alpha)),
        b: Math.round(lerpAngle16(this.previousPose.a.b, current.a.b, alpha)),
      },
    };
  }

  private buildSnapshot(alpha: number): WorldSnapshot {
    this.actor.transform = this.interpolatedTransform(alpha);
    return {
      camera: this.cameraPose.posAtt,
      cameraZoom: this.cameraPose.zoom,
      environment: this.options.environment,
      gpuField: this.options.gpuField,
      dynamicActors: [this.actor],
      smokeGeometry: emptySmokeGeometry(),
      vaporGeometry: emptySmokeGeometry(),
    };
  }

  private render(alpha: number): void {
    this.options.renderer.render(this.buildSnapshot(alpha));
    this.hudView.update({
      vehicle: this.vehicle,
      cameraMode: this.cameraMode,
      paused: this.paused,
      spawnMode: this.options.spawnMode,
      aircraftName: this.spec.label,
      cameraDistance: this.cameraPose.distance,
      runwayState: this.worldQuery.describeRunwayState(
        this.vehicle.position,
        this.vehicle.attitude.h
      ),
    });
  }
}
