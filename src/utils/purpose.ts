import type { PathPurpose } from "../types";

/**
 * Classify a filesystem path by its likely cleanup risk / purpose.
 * Mirrors `crates/disk-map-core/src/policy.rs::classify_path_purpose`.
 */
export function classifyPathPurpose(path: string): PathPurpose {
  const raw = path.replace(/\\/g, "/").toLowerCase();
  const trimmed = raw.replace(/^\/+|\/+$/g, "");
  const normalized = trimmed.length === 0 ? "/" : `/${trimmed}/`;

  if (
    normalized.includes(".gguf") ||
    normalized.includes(".safetensors") ||
    normalized.includes("/huggingface/") ||
    normalized.includes("/ollama/") ||
    normalized.includes("/checkpoints/") ||
    normalized.includes("weights") ||
    normalized.includes("models/")
  ) {
    return "model_weights";
  }

  if (
    normalized.includes("/caches/") ||
    normalized.includes("/cache/") ||
    normalized.includes("/.cache/") ||
    normalized.includes("/deriveddata/") ||
    normalized.includes("/modulecache") ||
    normalized.includes("/.npm") ||
    normalized.includes("/.pnpm") ||
    normalized.includes("/.bun/install/cache") ||
    normalized.includes("/.cargo/registry") ||
    normalized.includes("/go-build") ||
    normalized.includes("/__pycache__")
  ) {
    return "rebuildable_cache";
  }

  if (
    normalized.includes("/target/") ||
    normalized.includes("/node_modules") ||
    normalized.includes("/build/") ||
    normalized.includes("/dist/") ||
    normalized.includes("/.next/") ||
    normalized.includes("/pods/") ||
    normalized.includes("/intermediates.noindex")
  ) {
    return "build_output";
  }

  if (
    normalized.includes("/containers/") ||
    normalized.includes("/group containers/") ||
    normalized.includes("/application support/") ||
    normalized.includes("/library/mail/") ||
    normalized.includes("/library/messages/")
  ) {
    return "app_data";
  }

  return "general";
}
