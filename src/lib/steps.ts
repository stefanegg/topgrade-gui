import { invoke } from "@tauri-apps/api/core";

/** steps/mod.rs `StepInfo`: a topgrade step that can be skipped. */
export interface StepInfo {
  /** Identifier in topgrade's `[misc] disable` (`hermes_agent`). */
  id: string;
  label: string;
  /** Other names topgrade prints for it. */
  names: string[];
  /** Found by the last dry run. */
  detected: boolean;
  skipped: boolean;
}

/** steps/mod.rs `SkippedSteps`. */
export interface SkippedSteps {
  configPath: string;
  /** The config can't be read or parsed; nothing can be changed. */
  error: string | null;
  steps: StepInfo[];
  /** Skipped names topgrade doesn't know. */
  unknown: string[];
  fromTopgrade: boolean;
  otherFiles: boolean;
  tableVersion: string;
}

/** steps/mod.rs `StepRef`. */
export interface StepRef {
  id: string;
  label: string;
  /** Already skipped. */
  skipped: boolean;
}

export function loadSkippedSteps(): Promise<SkippedSteps> {
  return invoke<SkippedSteps>("get_skipped_steps");
}

/** Adds the step to topgrade's `[misc] disable` (or removes it). */
export function setStepSkipped(id: string, skipped: boolean): Promise<SkippedSteps> {
  return invoke<SkippedSteps>("set_step_skipped", { id, skipped });
}

/** The step identifier behind a run's step; `summary` is its result line name. */
export function findStep(summary: string | null, step: string): Promise<StepRef | null> {
  return invoke<StepRef | null>("find_step", { summary, step });
}
