import type { MapEnvironment } from "./types";

export type RenderQuality = "parity" | "balanced" | "max";
export type WeatherPreset = "clear" | "haze" | "overcast";

export interface RenderQualitySettings {
  renderScale: number;
  cloudMultiplier: number;
  fogMultiplier: number;
  shadowMultiplier: number;
}

export function qualitySettings(quality: RenderQuality): RenderQualitySettings {
  if (quality === "max") {
    return { renderScale: 1, cloudMultiplier: 1.25, fogMultiplier: 1.1, shadowMultiplier: 1.15 };
  }
  if (quality === "balanced") {
    return { renderScale: 0.85, cloudMultiplier: 0.9, fogMultiplier: 1, shadowMultiplier: 0.9 };
  }
  return { renderScale: 1, cloudMultiplier: 0, fogMultiplier: 0, shadowMultiplier: 0 };
}

export function applyRenderPreset(
  source: MapEnvironment,
  quality: RenderQuality,
  weather: WeatherPreset
): MapEnvironment {
  const settings = qualitySettings(quality);
  const environment = structuredClone(source);
  environment.cloud.density *= settings.cloudMultiplier;
  environment.keyLight.shadowStrength *= settings.shadowMultiplier;
  if (quality === "parity") {
    environment.fog.density = 0;
  } else {
    environment.fog.density *= settings.fogMultiplier;
  }
  if (weather === "haze") {
    environment.fog.density = Math.max(environment.fog.density, 0.012);
    environment.fog.end *= 0.65;
  } else if (weather === "overcast") {
    environment.cloud.coverage = Math.max(environment.cloud.coverage, 0.82);
    environment.cloud.density = Math.max(environment.cloud.density, 0.9);
    environment.keyLight.intensity *= 0.62;
    environment.hemisphere.intensity *= 0.82;
  }
  return environment;
}
