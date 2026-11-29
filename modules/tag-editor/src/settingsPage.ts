// The module's Settings page: the Track editor's layout, an ordered list of
// groups and fields (half or full width, multi-line), not a free-form
// designer. Saved in the setting "layout".

import type { Pulsar } from "pulsar";
import { h, message, replace } from "../../shared/dom";
import { DEFAULT_LAYOUT, loadFields, loadLayout, type FieldDef, type LayoutGroup } from "./fields";

export function mountSettingsPage(pulsar: Pulsar, root: HTMLElement): () => void {
  const list = h("div", { class: "te-layout" });
  const status = h("span", { class: "pulsar-muted" });
  root.append(
    h(
      "div",
      { class: "te-settings" },
      h("h3", null, "Track editor layout"),
      h("p", { class: "pulsar-muted" }, "Groups and fields in the order the Track editor shows them. Half-width fields sit two to a row."),
      list,
      h(
        "p",
        { class: "te-layout-actions" },
        h("button", { class: "pulsar-button pulsar-button--small", onclick: () => addGroup() }, "Add group"),
        h("button", { class: "pulsar-button pulsar-button--small", onclick: () => reset() }, "Reset to default"),
        status,
      ),
    ),
  );

  let defs: FieldDef[] = [];
  let layout: LayoutGroup[] = [];
  let gone = false;

  const persist = async () => {
    try {
      await pulsar.settings.set("layout", layout as never);
      status.textContent = "Saved.";
    } catch (e) {
      status.textContent = message(e);
    }
  };
  const change = () => {
    draw();
    void persist();
  };
  const move = <T,>(arr: T[], i: number, d: number) => {
    const j = i + d;
    if (j < 0 || j >= arr.length) return;
    [arr[i], arr[j]] = [arr[j], arr[i]];
    change();
  };
  const addGroup = () => {
    layout.push({ name: "New group", fields: [] });
    change();
  };
  const reset = () => {
    if (!window.confirm("Use the default layout?")) return;
    layout = structuredClone(DEFAULT_LAYOUT);
    change();
  };

  const draw = () => {
    const placed = new Set(layout.flatMap((g) => g.fields.map((f) => f.id)));
    replace(
      list,
      layout.map((g, gi) => {
        const name = h("input", { class: "pulsar-input te-group-name", value: g.name });
        name.addEventListener("change", () => {
          g.name = name.value.trim() || "Group";
          void persist();
        });
        const add = h(
          "select",
          { class: "pulsar-select" },
          h("option", { value: "" }, "Add a field…"),
          defs.filter((d) => !placed.has(d.id)).map((d) => h("option", { value: d.id }, d.name)),
        );
        add.addEventListener("change", () => {
          if (!add.value) return;
          g.fields.push({ id: add.value, width: "half" });
          change();
        });
        return h(
          "div",
          { class: "te-layout-group" },
          h(
            "div",
            { class: "te-layout-head" },
            name,
            h("button", { class: "pulsar-icon-button", title: "Move up", onclick: () => move(layout, gi, -1) }, "↑"),
            h("button", { class: "pulsar-icon-button", title: "Move down", onclick: () => move(layout, gi, 1) }, "↓"),
            h("button", { class: "pulsar-icon-button", title: "Remove the group", onclick: () => (layout.splice(gi, 1), change()) }, "×"),
          ),
          h(
            "ul",
            { class: "pulsar-list te-layout-fields" },
            g.fields.map((f, fi) => {
              const width = h("select", { class: "pulsar-select" }, h("option", { value: "half", selected: f.width === "half" }, "Half"), h("option", { value: "full", selected: f.width === "full" }, "Full"));
              width.addEventListener("change", () => {
                f.width = width.value as "half" | "full";
                void persist();
              });
              const multi = h("input", { type: "checkbox", checked: !!f.multiline });
              multi.addEventListener("change", () => {
                f.multiline = multi.checked;
                void persist();
              });
              return h(
                "li",
                null,
                h("span", { class: "te-layout-name" }, defs.find((d) => d.id === f.id)?.name ?? f.id),
                width,
                h("label", { class: "pulsar-checkbox" }, multi, "Multi-line"),
                h("button", { class: "pulsar-icon-button", title: "Move up", onclick: () => move(g.fields, fi, -1) }, "↑"),
                h("button", { class: "pulsar-icon-button", title: "Move down", onclick: () => move(g.fields, fi, 1) }, "↓"),
                h("button", { class: "pulsar-icon-button", title: "Remove", onclick: () => (g.fields.splice(fi, 1), change()) }, "×"),
              );
            }),
          ),
          add,
        );
      }),
    );
  };

  void (async () => {
    [defs, layout] = await Promise.all([loadFields(pulsar), loadLayout(pulsar)]);
    layout = structuredClone(layout);
    if (!gone) draw();
  })().catch((e) => (status.textContent = message(e)));
  return () => {
    gone = true;
  };
}
