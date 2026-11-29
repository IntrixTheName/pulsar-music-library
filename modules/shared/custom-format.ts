// The fields of a custom ffmpeg format, shared by Sync's Convert step and the
// Library Manager's Inbox. There is no free text: every field is checked by the
// backend (`CustomFormat::build`), which also builds the command shown read-only.

import type { CustomFormat, EncoderInfo, Pulsar } from "pulsar";
import { h, message } from "./dom";

export const DEFAULT_CUSTOM: CustomFormat = { encoder: "mp3", mode: "cbr", value: 192, sampleRate: null, channels: null };

export const CUSTOM_FORMAT_CSS = `
.cf-row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-3); }
.cf-custom { display: flex; flex-direction: column; gap: var(--space-2); }
.cf-command { font-family: var(--font-mono); font-size: var(--font-size-xs); color: var(--text-muted); word-break: break-all; user-select: text; }
.cf-num { width: 72px; }
`;

export interface CustomFormatOptions {
  pulsar: Pulsar;
  /** Edited in place. */
  format: CustomFormat;
  encoders: EncoderInfo[];
  /** Encoders the installed ffmpeg has; null until its path is set and works. */
  ffmpegEncoders: Record<string, boolean> | null;
  /** An extra class for the outer element. */
  className?: string;
  /** A field changed. `redraw`: the fields on offer changed, so draw the editor again. */
  changed(redraw: boolean): void;
}

/** The extension a custom format's files get. */
export function customExtension(format: CustomFormat | null | undefined, encoders: EncoderInfo[]): string | null {
  return encoders.find((e) => e.id === format?.encoder)?.extension ?? null;
}

/** A lossless custom format keeps everything its source has. */
export function customIsLossless(format: CustomFormat | null | undefined, encoders: EncoderInfo[]): boolean {
  return encoders.find((e) => e.id === format?.encoder)?.modes.every((m) => m.mode === "lossless") ?? false;
}

export function customFormatEditor(options: CustomFormatOptions): HTMLElement {
  const { pulsar, format: c, encoders, ffmpegEncoders, changed } = options;
  // Only what the installed ffmpeg has, once its path is known.
  const usable = encoders.filter((e) => e.id === c.encoder || !ffmpegEncoders || ffmpegEncoders[e.encoder]);
  const encoder = encoders.find((e) => e.id === c.encoder);
  const mode = encoder?.modes.find((m) => m.mode === c.mode) ?? encoder?.modes[0];
  const command = h("code", { class: "cf-command" });
  const showCommand = () =>
    pulsar.export.formatInfo(c).then(
      (info) => {
        command.className = "cf-command";
        command.textContent = info.command;
      },
      (e) => {
        command.className = "cf-command pulsar-error";
        command.textContent = message(e);
      },
    );
  void showCommand();
  const edited = () => {
    changed(false);
    void showCommand();
  };
  const select = (choices: [string, string][], value: string, onChange: (v: string) => void) => {
    const el = h("select", { class: "pulsar-select" });
    for (const [v, label] of choices) {
      const o = h("option", { value: v }, label);
      if (v === value) o.selected = true;
      el.append(o);
    }
    el.addEventListener("change", () => onChange(el.value));
    return el;
  };
  const text = (v: number | null | undefined) => (v === null || v === undefined ? "" : String(v));
  const value = () => {
    if (!mode || mode.mode === "lossless") return null;
    const el = h("input", { class: "pulsar-input cf-num", type: "number", min: mode.min, max: mode.max, step: mode.step });
    el.value = text(c.value);
    el.addEventListener("input", () => {
      c.value = Number(el.value);
      edited();
    });
    return [el, h("span", { class: "pulsar-faint" }, mode.unit)];
  };
  return h(
    "div",
    { class: `cf-custom${options.className ? ` ${options.className}` : ""}` },
    h(
      "div",
      { class: "cf-row" },
      select(usable.map((e) => [e.id, e.label]), c.encoder, (v) => {
        const next = encoders.find((e) => e.id === v);
        c.encoder = v;
        c.mode = next?.modes[0].mode ?? "cbr";
        c.value = next?.modes[0].default ?? 0;
        // Each encoder has its own sample rates.
        if (c.sampleRate && !next?.sampleRates.includes(c.sampleRate)) c.sampleRate = null;
        changed(true);
      }),
      (encoder?.modes.length ?? 0) > 1
        ? select((encoder?.modes ?? []).map((m) => [m.mode, m.label]), c.mode, (v) => {
            c.mode = v;
            c.value = encoder?.modes.find((m) => m.mode === v)?.default ?? 0;
            changed(true);
          })
        : null,
      value(),
      select([["", "Sample rate of the source"], ...(encoder?.sampleRates ?? []).map((r): [string, string] => [String(r), `${r / 1000} kHz`])], text(c.sampleRate), (v) => {
        c.sampleRate = v ? Number(v) : null;
        edited();
      }),
      select([["", "Channels of the source"], ["1", "Mono"], ["2", "Stereo"]], text(c.channels), (v) => {
        c.channels = v ? Number(v) : null;
        edited();
      }),
    ),
    command,
  );
}
