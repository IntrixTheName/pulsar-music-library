// Library Manager (official module): Organize moves library files to where a
// path template says; Inbox brings new files into the library. Both preview
// first and run only when asked. Pulsar's core checks every path, confirms each
// run itself, and moves the files (`library.moveFiles`, `library.importFiles`);
// this module only works out where files should go.

import type { Pulsar } from "pulsar";
import { h, replace, style } from "../../shared/dom";
import { SAVED_FORMATS_CSS, mountSavedFormats } from "../../shared/saved-formats";
import { mountInbox } from "./inbox";
import { mountOrganize } from "./organize";
import { CSS } from "./style";

const ICON =
  '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/><path d="m9 14 3 3 3-3"/><path d="M12 10v7"/></svg>';

type Mode = "organize" | "inbox";

export async function activate(pulsar: Pulsar) {
  pulsar.ui.registerSettingsPage((root) => {
    root.append(style(SAVED_FORMATS_CSS));
    return mountSavedFormats(pulsar, root, { deleteNote: "Inbox files set to it go back to Keep." });
  });
  pulsar.ui.registerView({
    id: "manager",
    label: "Library Manager",
    icon: ICON,
    sidebar: false,
    right: false,
    main: (root) => {
      const select = h("select", { class: "pulsar-select" }, h("option", { value: "organize" }, "Organize"), h("option", { value: "inbox" }, "Inbox"));
      const stage = h("div", { class: "lm-stage" });
      root.append(style(CSS), h("div", { class: "lm-view" }, h("div", { class: "pulsar-toolbar" }, h("label", { class: "lm-view-label" }, "View", select)), stage));
      let cleanup: (() => void) | null = null;
      const show = () => {
        cleanup?.();
        replace(stage);
        const el = h("div", { class: "lm-stage-inner" });
        stage.append(el);
        cleanup = (select.value as Mode) === "organize" ? mountOrganize(pulsar, el) : mountInbox(pulsar, el);
      };
      select.addEventListener("change", show);
      show();
      return () => cleanup?.();
    },
  });
}
