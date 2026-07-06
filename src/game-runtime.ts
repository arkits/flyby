import type {
  AppMode,
  Attitude,
  CameraMode,
  CameraPose,
  DynamicActorSnapshot,
  Field,
  GpuField,
  MapEnvironment,
  PosAtt,
  SimulatorSpawnMode,
  VehicleCommand,
  VehicleSpec,
  VehicleState,
  Vec3,
  WorldSnapshot,
} from "./types";
import { convLtoG, cos16, makeTrigonomy, rotFastLtoG, rotGtoL, sin16, vec3 } from "./math";
import { clampCameraPitch, downloadFrame, wrapAngle16 } from "./input";
import { Renderer } from "./renderer";
import { updateVehicleCamera } from "./sim/camera";
import { GameHudView } from "./sim/hud";
import { DebugInputController, GameplayInputController } from "./sim/input";
import { createInitialVehicleState } from "./sim/scenario";
import { fallbackAsset, type ModelAsset, resolveVehicleSpec } from "./sim/vehicle-registry";
import { WorldQueryService } from "./world-query";

const FIXED_STEP = 1 / 120;
const ANGLE16_PER_DEGREE = 0x10000 / 360;
const RAD_TO_DEG = 180 / Math.PI;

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

function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value));
}

function lerp(a: number, b: number, t: number): number {
  return a + (b - a) * t;
}

function expDamp(current: number, target: number, lambda: number, dt: number): number {
  const t = 1 - Math.exp(-lambda * dt);
  return lerp(current, target, t);
}

function addVec3(a: Vec3, b: Vec3): Vec3 {
  return { x: a.x + b.x, y: a.y + b.y, z: a.z + b.z };
}

function mulVec3(value: Vec3, scalar: number): Vec3 {
  return { x: value.x * scalar, y: value.y * scalar, z: value.z * scalar };
}

function dotVec3(a: Vec3, b: Vec3): number {
  return a.x * b.x + a.y * b.y + a.z * b.z;
}

function lengthVec3(value: Vec3): number {
  return Math.hypot(value.x, value.y, value.z);
}

function normalizeVec3(value: Vec3): Vec3 {
  const length = lengthVec3(value);
  if (length <= 1e-6) {
    return { x: 0, y: 0, z: 1 };
  }
  return {
    x: value.x / length,
    y: value.y / length,
    z: value.z / length,
  };
}

function lerpVec3(a: Vec3, b: Vec3, t: number): Vec3 {
  return {
    x: lerp(a.x, b.x, t),
    y: lerp(a.y, b.y, t),
    z: lerp(a.z, b.z, t),
  };
}

function degreesToAngle16(degrees: number): number {
  return degrees * ANGLE16_PER_DEGREE;
}

function lerpAngle16(current: number, target: number, t: number): number {
  let delta = wrapAngle16(target - current);
  if (delta > 0x8000) {
    delta -= 0x10000;
  }
  return wrapAngle16(current + delta * t);
}

function transformDirection(attitude: Attitude, local: Vec3): Vec3 {
  const world = vec3(0, 0, 0);
  rotFastLtoG(world, local, makeTrigonomy(attitude));
  return world;
}

function flattenXZ(value: Vec3): Vec3 {
  return normalizeVec3({ x: value.x, y: 0, z: value.z });
}

function localVelocity(linearVelocity: Vec3, attitude: Attitude): Vec3 {
  const local = vec3(0, 0, 0);
  rotGtoL(local, linearVelocity, attitude);
  return local;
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

  constructor(options: GameRuntimeOptions) {
    this.options = options;
    this.worldQuery = new WorldQueryService(options.field);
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
    const command = this.gameplayInput.sample(this.vehicle.spec.kind);
    if (this.vehicle.spec.kind === "aircraft") {
      this.stepAircraft(command, dt);
    } else {
      this.stepCar(command, dt);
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

  private stepAircraft(command: VehicleCommand, dt: number): void {
    const spec = this.vehicle.spec.aircraft;
    if (!spec) return;

    const localVel = localVelocity(this.vehicle.linearVelocity, this.vehicle.attitude);
    const speed = lengthVec3(this.vehicle.linearVelocity);
    const forwardSpeed = localVel.z;
    const aoaDeg = Math.atan2(-localVel.y, Math.max(8, Math.abs(forwardSpeed))) * RAD_TO_DEG;
    const stallByAngle = clamp((Math.abs(aoaDeg) - spec.stallAngleDeg) / spec.stallAngleDeg, 0, 1);
    const stallBySpeed = clamp((spec.stallSpeed - forwardSpeed) / spec.stallSpeed, 0, 1);
    const stall = Math.max(stallByAngle, stallBySpeed);
    const controlAuthority = 1 - stall * 0.7;

    this.vehicle.throttle = clamp(lerp(this.vehicle.throttle, command.throttle, dt * 2.5), 0, 1);
    this.vehicle.boost = command.boost;
    this.vehicle.brake = command.brake;

    const targetYawRate = command.yaw * spec.yawRate * controlAuthority;
    const targetPitchRate = command.pitch * spec.pitchRate * controlAuthority;
    const targetRollRate = command.roll * spec.rollRate * controlAuthority;
    this.vehicle.angularVelocity.x = expDamp(this.vehicle.angularVelocity.x, targetYawRate, 5, dt);
    this.vehicle.angularVelocity.y = expDamp(
      this.vehicle.angularVelocity.y,
      targetPitchRate,
      5,
      dt
    );
    this.vehicle.angularVelocity.z = expDamp(this.vehicle.angularVelocity.z, targetRollRate, 6, dt);

    this.vehicle.attitude.h = wrapAngle16(
      this.vehicle.attitude.h + degreesToAngle16(this.vehicle.angularVelocity.x * dt)
    );
    this.vehicle.attitude.p = clampCameraPitch(
      this.vehicle.attitude.p + degreesToAngle16(this.vehicle.angularVelocity.y * dt)
    );
    this.vehicle.attitude.b = wrapAngle16(
      this.vehicle.attitude.b + degreesToAngle16(this.vehicle.angularVelocity.z * dt)
    );

    const thrust = spec.thrust * this.vehicle.throttle + spec.boostThrust * this.vehicle.boost;
    const liftScale = clamp(1 - stall * 0.9, 0.08, 1);
    const localForce = {
      x: -localVel.x * spec.sideDrag * Math.max(16, speed),
      y: forwardSpeed * forwardSpeed * spec.liftPower * liftScale - localVel.y * spec.drag * 180,
      z: thrust - Math.sign(localVel.z || 1) * localVel.z * localVel.z * spec.drag * 180,
    };
    if (stall > 0.2) {
      localForce.y -= stall * 36000;
    }

    const worldForce = transformDirection(this.vehicle.attitude, localForce);
    worldForce.y -= this.vehicle.spec.mass * 9.81;
    const acceleration = mulVec3(worldForce, 1 / this.vehicle.spec.mass);
    this.vehicle.linearVelocity = addVec3(this.vehicle.linearVelocity, mulVec3(acceleration, dt));

    const maxSpeed = spec.maxSpeed + this.vehicle.boost * 35;
    const newSpeed = lengthVec3(this.vehicle.linearVelocity);
    if (newSpeed > maxSpeed) {
      this.vehicle.linearVelocity = mulVec3(normalizeVec3(this.vehicle.linearVelocity), maxSpeed);
    }

    const ground = this.worldQuery.sampleGround(this.vehicle.position);
    let nextPosition = addVec3(this.vehicle.position, mulVec3(this.vehicle.linearVelocity, dt));
    nextPosition = this.resolveObstacleCollision(nextPosition, 3.5);
    if (ground.hit && nextPosition.y <= ground.height + 6) {
      nextPosition.y = ground.height + 6;
      this.vehicle.linearVelocity.y = Math.max(0, this.vehicle.linearVelocity.y);
      this.vehicle.grounded = true;
    } else {
      this.vehicle.grounded = false;
    }

    this.vehicle.position = nextPosition;
    this.vehicle.engineRpm = 1400 + Math.max(0, forwardSpeed) * 55;
    this.vehicle.aoaDeg = aoaDeg;
    this.vehicle.stall = stall;
  }

  private stepCar(command: VehicleCommand, dt: number): void {
    const spec = this.vehicle.spec.car;
    if (!spec) return;

    this.vehicle.throttle = command.throttle;
    this.vehicle.brake = command.brake;
    this.vehicle.steer = command.steer;
    this.vehicle.boost = command.handbrake;

    const forwardFlat = {
      x: -sin16(this.vehicle.attitude.h),
      y: 0,
      z: cos16(this.vehicle.attitude.h),
    };
    const rightFlat = {
      x: forwardFlat.z,
      y: 0,
      z: -forwardFlat.x,
    };

    const forwardSpeed = dotVec3(this.vehicle.linearVelocity, forwardFlat);
    const lateralSpeed = dotVec3(this.vehicle.linearVelocity, rightFlat);
    let driveForce = command.throttle * spec.engineForce;
    if (command.brake > 0.05) {
      if (Math.abs(forwardSpeed) < 2 && command.throttle < 0.1) {
        driveForce -= command.brake * spec.reverseForce;
      } else {
        driveForce -= Math.sign(forwardSpeed || 1) * spec.brakeForce * command.brake;
      }
    }
    if (command.handbrake > 0.05) {
      driveForce -= Math.sign(forwardSpeed || 1) * spec.handbrakeForce * command.handbrake * 0.4;
    }

    const dragForward = -forwardSpeed * 1.9;
    const dragLateral = -lateralSpeed * spec.lateralGrip * (command.handbrake > 0.05 ? 0.24 : 1);
    const forwardAccel = driveForce / this.vehicle.spec.mass + dragForward;
    const lateralAccel = dragLateral;
    let newVelocity = addVec3(
      this.vehicle.linearVelocity,
      addVec3(mulVec3(forwardFlat, forwardAccel * dt), mulVec3(rightFlat, lateralAccel * dt))
    );

    const flatSpeed = lengthVec3({ x: newVelocity.x, y: 0, z: newVelocity.z });
    if (flatSpeed > spec.maxSpeed) {
      const flat = flattenXZ(newVelocity);
      newVelocity = {
        x: flat.x * spec.maxSpeed,
        y: newVelocity.y,
        z: flat.z * spec.maxSpeed,
      };
    }

    const steerAuthority = clamp(flatSpeed / 16, 0.15, 1);
    const yawRateTarget =
      command.steer * spec.steerAngleDeg * steerAuthority * (1 + command.handbrake * 0.35) * 3.2;
    this.vehicle.angularVelocity.x = expDamp(this.vehicle.angularVelocity.x, yawRateTarget, 7, dt);
    this.vehicle.attitude.h = wrapAngle16(
      this.vehicle.attitude.h + degreesToAngle16(this.vehicle.angularVelocity.x * dt)
    );

    const wheelHeights: number[] = [];
    let compressionTotal = 0;
    let groundedCount = 0;
    const trig = makeTrigonomy(this.vehicle.attitude);
    spec.wheels.forEach((wheel, index) => {
      const mount = vec3(0, 0, 0);
      convLtoG(mount, wheel.localPosition, {
        p: this.vehicle.position,
        a: this.vehicle.attitude,
        t: trig,
      });
      const sample = this.worldQuery.sampleGround(mount);
      const wheelBottom = mount.y - (wheel.radius + wheel.suspensionRestLength);
      const compression = sample.hit
        ? clamp((sample.height - wheelBottom) / wheel.suspensionRestLength, 0, 1)
        : 0;
      this.vehicle.wheelCompression[index] = compression;
      this.vehicle.wheelGrounded[index] = sample.hit && compression > 0;
      compressionTotal += compression;
      if (sample.hit) {
        wheelHeights.push(sample.height + wheel.radius);
      }
      if (this.vehicle.wheelGrounded[index]) {
        groundedCount += 1;
      }
    });

    const avgWheelHeight =
      wheelHeights.length > 0
        ? wheelHeights.reduce((sum, value) => sum + value, 0) / wheelHeights.length
        : this.vehicle.position.y - spec.rideHeight;
    const avgCompression = spec.wheels.length > 0 ? compressionTotal / spec.wheels.length : 0;

    let nextPosition = addVec3(this.vehicle.position, mulVec3(newVelocity, dt));
    nextPosition = this.resolveObstacleCollision(nextPosition, 1.5);
    nextPosition.y = avgWheelHeight + spec.rideHeight + avgCompression * 0.12;
    nextPosition = this.worldQuery.constrainPointAboveGround(nextPosition, spec.rideHeight);
    this.vehicle.position = nextPosition;
    this.vehicle.linearVelocity = {
      x: newVelocity.x,
      y: 0,
      z: newVelocity.z,
    };
    this.vehicle.grounded = groundedCount > 0;

    const frontAverage =
      ((this.vehicle.wheelCompression[0] ?? 0) + (this.vehicle.wheelCompression[1] ?? 0)) * 0.5;
    const rearAverage =
      ((this.vehicle.wheelCompression[2] ?? 0) + (this.vehicle.wheelCompression[3] ?? 0)) * 0.5;
    const leftAverage =
      ((this.vehicle.wheelCompression[0] ?? 0) + (this.vehicle.wheelCompression[2] ?? 0)) * 0.5;
    const rightAverage =
      ((this.vehicle.wheelCompression[1] ?? 0) + (this.vehicle.wheelCompression[3] ?? 0)) * 0.5;
    const targetPitch = degreesToAngle16((rearAverage - frontAverage) * 9);
    const targetBank = degreesToAngle16(
      (leftAverage - rightAverage) * 12 - command.steer * flatSpeed * 0.8
    );
    this.vehicle.attitude.p = lerpAngle16(
      this.vehicle.attitude.p,
      targetPitch,
      clamp(dt * 5, 0, 1)
    );
    this.vehicle.attitude.b = lerpAngle16(this.vehicle.attitude.b, targetBank, clamp(dt * 6, 0, 1));
    this.vehicle.engineRpm = 1200 + Math.max(0, Math.abs(forwardSpeed)) * 110;
    this.vehicle.aoaDeg = 0;
    this.vehicle.stall = 0;
  }

  private resolveObstacleCollision(nextPosition: Vec3, clearance: number): Vec3 {
    const hit = this.worldQuery.raycastSegment(this.vehicle.position, nextPosition, 28);
    if (hit === null || hit.kind !== "obstacle") {
      return nextPosition;
    }

    this.vehicle.linearVelocity = {
      x: this.vehicle.linearVelocity.x * 0.18,
      y: Math.max(0, this.vehicle.linearVelocity.y * 0.1),
      z: this.vehicle.linearVelocity.z * 0.18,
    };
    return addVec3(hit.point, mulVec3(hit.normal, clearance));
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
