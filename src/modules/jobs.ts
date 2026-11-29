// Module jobs (Pulsar 0.4): handles for long-running backend work.
//
// A call such as `library.findLeftoverFiles` returns the job's first state at
// once; the backend then reports progress and the end as `module:job` events
// (src-tauri/src/modules/jobs.rs). Each event updates the job's record here,
// notifies its handles' `onProgress` listeners and the module's `jobs.changed`
// subscribers, and settles `done` when the job ends.

import type { Job, JobInfo } from "../../examples/modules/pulsar";
import type { ModuleContext } from "./context";
import { emitToModule } from "./context";

/** A `module:job` payload (JobInfo plus the owning module). */
export interface JobEvent extends JobInfo {
  moduleId: string;
}

interface Record {
  info: JobInfo;
  listeners: Set<(info: JobInfo) => void>;
  done: Promise<unknown>;
  settle: (info: JobInfo) => void;
}

const records = new Map<number, Record>();

function strip(event: JobEvent): JobInfo {
  const { moduleId: _moduleId, ...info } = event;
  return info;
}

function recordFor(info: JobInfo): Record {
  const existing = records.get(info.id);
  if (existing) return existing;
  let settle: (info: JobInfo) => void = () => {};
  const done = new Promise<unknown>((resolve, reject) => {
    settle = (i) => {
      if (i.state === "finished") resolve(i.result);
      else if (i.state === "failed") reject(new Error(i.error ?? "the job failed"));
      else if (i.state === "cancelled") {
        const e = new Error("the job was cancelled");
        e.name = "AbortError";
        reject(e);
      }
    };
  });
  // Nobody may await `done`; don't report that as an unhandled rejection.
  done.catch(() => {});
  const record: Record = { info, listeners: new Set(), done, settle };
  records.set(info.id, record);
  if (info.state !== "running") settle(info);
  return record;
}

/** A backend `module:job` event. */
export function onJobEvent(event: JobEvent) {
  const info = strip(event);
  const record = recordFor(info);
  // Events can arrive out of order with the start call's reply; never go back to running.
  if (record.info.state !== "running" && info.state === "running") return;
  record.info = info;
  for (const listener of record.listeners) {
    try {
      listener(info);
    } catch (e) {
      console.error(`[module ${event.moduleId}] job listener failed`, e);
    }
  }
  if (info.state !== "running") record.settle(info);
  emitToModule(event.moduleId, "jobs.changed", info);
}

/** The module-facing handle of a job (`cancel` goes through the module's API call). */
export function jobHandle<T>(ctx: ModuleContext, info: JobInfo, cancel: (id: number) => Promise<boolean>): Job<T> {
  const record = recordFor(info);
  if (record.info.state === "running" && info.state !== "running") {
    record.info = info;
    record.settle(info);
  }
  return Object.freeze({
    id: info.id,
    info: () => record.info,
    onProgress: (handler: (info: JobInfo) => void) => {
      record.listeners.add(handler);
      return ctx.track(() => record.listeners.delete(handler));
    },
    cancel: () => cancel(info.id),
    done: record.done as Promise<T>,
  });
}
