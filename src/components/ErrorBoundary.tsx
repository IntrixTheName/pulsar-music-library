import { Component, type ErrorInfo, type ReactNode } from "react";

/** An error's text for the message on screen. */
export function errorText(error: unknown): string {
  if (error instanceof Error) return error.message;
  return typeof error === "string" ? error : String(error);
}

interface Props {
  children: ReactNode;
  /** The whole app failed: offer a reload, since there's nothing else to use. */
  fatal?: boolean;
}

interface State {
  error: string | null;
}

/**
 * Keeps a rendering error to the region it happened in, so one failing view
 * shows a message and the nav bar, Settings and playback keep working. Without
 * one, React removes everything on the page.
 */
export class ErrorBoundary extends Component<Props, State> {
  state: State = { error: null };

  static getDerivedStateFromError(error: unknown): State {
    return { error: errorText(error) };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    console.error("A view stopped working:", error, info.componentStack);
  }

  render() {
    const { error } = this.state;
    if (error === null) return this.props.children;
    if (this.props.fatal) {
      return (
        <div className="app-fatal" role="alert">
          <h1>Pulsar stopped working</h1>
          <pre className="error-detail">{error}</pre>
          <button className="button" onClick={() => window.location.reload()}>
            Reload
          </button>
        </div>
      );
    }
    return (
      <div className="view-error" role="alert">
        <strong>This part of Pulsar stopped working.</strong>
        <pre className="error-detail">{error}</pre>
        <p>Other views and Settings still work. If this started after changing a setting, change it back and try again.</p>
        <button className="button" onClick={() => this.setState({ error: null })}>
          Try again
        </button>
      </div>
    );
  }
}
