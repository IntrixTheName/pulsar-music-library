// A module's own Settings group: the fields declared in its module.toml,
// drawn like Pulsar's settings (same rows and help tips), then the page it
// registered with `pulsar.ui.registerSettingsPage`, if any.

import { useEffect, useState, type ComponentType } from "react";
import type { SettingValue } from "../../../examples/modules/pulsar";
import { api, errorMessage } from "../../ipc";
import { notifySettingChanged, subscribeSettings } from "../../modules/context";
import { useModuleStore } from "../../modules/store";
import type { ModuleSettingField } from "../../types";
import { HelpArea } from "./Help";

const pages = new Map<string, ComponentType>();

/** A stable page component per module id. */
export function moduleSettingsPage(moduleId: string): ComponentType {
  let page = pages.get(moduleId);
  if (!page) {
    const Page = () => <ModuleSettingsPage moduleId={moduleId} />;
    pages.set(moduleId, Page);
    page = Page;
  }
  return page;
}

type Values = Record<string, SettingValue>;

function ModuleSettingsPage({ moduleId }: { moduleId: string }) {
  const info = useModuleStore((s) => s.list?.modules.find((m) => m.id === moduleId));
  const Page = useModuleStore((s) => s.settingsPages[moduleId]);
  const [values, setValues] = useState<Values | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    api.modules.call<Values>(moduleId, "settings.getAll").then(setValues, (e) => setError(errorMessage(e)));
    return subscribeSettings((id, key, value) => {
      if (id === moduleId) setValues((v) => ({ ...v, [key]: value }));
    });
  }, [moduleId]);

  const save = async (key: string, value: SettingValue) => {
    setError(null);
    try {
      const stored = await api.modules.call<SettingValue>(moduleId, "settings.set", { key, value });
      notifySettingChanged(moduleId, key, stored);
    } catch (e) {
      setError(errorMessage(e));
    }
  };

  if (!info) return null;
  return (
    <>
      {values &&
        sections(info.settings).map(({ title, fields }) => (
          <section className="settings-section" key={title ?? ""}>
            {title && <h3>{title}</h3>}
            {fields.map((field) => (
              <FieldRow key={field.key} field={field} value={values[field.key] ?? null} onChange={(v) => void save(field.key, v)} />
            ))}
          </section>
        ))}
      {info.settings.some((f) => values && values[f.key] !== f.default) && (
        <div className="settings-actions">
          <button
            className="button"
            onClick={async () => {
              for (const f of info.settings) await save(f.key, null);
            }}
          >
            Reset to default
          </button>
        </div>
      )}
      {error && <p className="settings-error">{error}</p>}
      {Page && (
        <section className="settings-section">
          <Page />
        </section>
      )}
      <p className="settings-hint module-settings-about">
        {info.name} {info.version}
        {info.author && ` by ${info.author}`}
      </p>
    </>
  );
}

/** Fields by `section`, each section where its first field is declared. */
function sections(fields: ModuleSettingField[]): { title: string | null; fields: ModuleSettingField[] }[] {
  const out: { title: string | null; fields: ModuleSettingField[] }[] = [];
  for (const field of fields) {
    const title = field.section?.trim() || null;
    const section = out.find((s) => s.title === title);
    if (section) section.fields.push(field);
    else out.push({ title, fields: [field] });
  }
  return out;
}

function FieldRow({
  field,
  value,
  onChange,
}: {
  field: ModuleSettingField;
  value: SettingValue;
  onChange: (value: SettingValue) => void;
}) {
  const topic = { title: field.label, body: field.help || field.label };
  const [draft, setDraft] = useState(value === null ? "" : String(value));
  useEffect(() => setDraft(value === null ? "" : String(value)), [value]);

  if (field.type === "boolean") {
    return (
      <HelpArea topic={topic} className="settings-row">
        <span className="settings-label" />
        <label className="settings-check">
          <input type="checkbox" checked={value === true} onChange={(e) => onChange(e.currentTarget.checked)} />
          {field.label}
        </label>
      </HelpArea>
    );
  }
  if (field.type === "choice") {
    return (
      <HelpArea topic={topic} className="settings-row">
        <span className="settings-label">{field.label}</span>
        <select value={String(value ?? "")} onChange={(e) => onChange(e.currentTarget.value)}>
          {(field.options ?? []).map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      </HelpArea>
    );
  }
  const number = field.type === "number";
  const commit = () => {
    if (number) {
      const n = Number(draft);
      if (draft.trim() !== "" && Number.isFinite(n) && n !== value) onChange(n);
      else setDraft(value === null ? "" : String(value));
    } else if (draft !== value) {
      onChange(draft);
    }
  };
  return (
    <HelpArea topic={topic} className="settings-row">
      <span className="settings-label">{field.label}</span>
      <input
        className={number ? "module-setting-number" : "module-setting-text"}
        type={number ? "number" : "text"}
        min={field.min}
        max={field.max}
        step={field.step ?? "any"}
        value={draft}
        aria-label={field.label}
        onChange={(e) => setDraft(e.currentTarget.value)}
        onBlur={commit}
        onKeyDown={(e) => {
          if (e.key === "Enter") commit();
        }}
      />
      {field.unit && <span className="module-setting-unit">{field.unit}</span>}
    </HelpArea>
  );
}
