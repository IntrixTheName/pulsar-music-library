import { ContextMenu } from "./components/ContextMenu";
import { DbRecoveryDialog } from "./components/DbRecoveryDialog";
import { FirstRunSetup, useNeedsSetup } from "./components/FirstRunSetup";
import { useKeyboardShortcuts } from "./hooks/useKeyboardShortcuts";
import { useLibraryBootstrap } from "./hooks/useLibrary";
import { usePlaybackBootstrap } from "./hooks/usePlayback";
import { usePlaylistsBootstrap } from "./hooks/usePlaylists";
import { useSettingsBootstrap } from "./hooks/useSettings";
import { useUpdateCheckBootstrap } from "./hooks/useUpdates";
import { Shell } from "./layout/Shell";
import { useModulesBootstrap } from "./modules/host";
import { PlaylistDialogs } from "./panels/Playlists/PlaylistDialogs";
import { useSettingsStore } from "./store/settingsStore";

/** Everything that needs the loaded config (panel sizes, group-by, theme). */
function LoadedApp() {
  useLibraryBootstrap();
  usePlaybackBootstrap();
  usePlaylistsBootstrap();
  useKeyboardShortcuts();
  // After the core bootstraps, so modules find the library and playback state loading.
  useModulesBootstrap();
  useUpdateCheckBootstrap();
  const needsSetup = useNeedsSetup();

  return (
    <>
      <Shell />
      {needsSetup && <FirstRunSetup />}
      <DbRecoveryDialog />
      <PlaylistDialogs />
      <ContextMenu />
    </>
  );
}

export default function App() {
  const error = useSettingsBootstrap();
  const loaded = useSettingsStore((s) => s.config !== null);

  if (error) {
    return (
      <div className="app-fatal">
        <h1>Pulsar couldn't load its settings</h1>
        <pre className="error-detail">{error}</pre>
      </div>
    );
  }
  // The window is shown by the backend after geometry is restored; this
  // placeholder is visible for a few milliseconds at most.
  if (!loaded) return <div className="app-loading" />;
  return <LoadedApp />;
}
