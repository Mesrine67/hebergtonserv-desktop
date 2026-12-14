import React from "react";
import ReactDOM from "react-dom/client";
import { installGlobalDiagnostics } from "@/lib/app-diagnostics";

installGlobalDiagnostics();

function StartupSplash() {
  return (
    <main style={{
      width: "100vw", height: "100vh", display: "grid", placeItems: "center",
      overflow: "hidden", color: "#f8fafc", background: "#0b1220",
      fontFamily: "Inter, ui-sans-serif, system-ui, sans-serif",
    }}>
      <section style={{ width: 310, display: "grid", justifyItems: "center", gap: 12, textAlign: "center", padding: "22px 18px", border: "1px solid #26364d", borderRadius: 14, background: "#111a29", boxShadow: "0 16px 42px #03071266" }}>
        <div aria-hidden="true" style={{
          width: 46, height: 46, display: "grid", placeItems: "center", borderRadius: 14,
          border: "1px solid #294267", background: "linear-gradient(145deg, #1b3558, #101d31)",
          color: "#8ec5ff", fontSize: 24, fontWeight: 750, boxShadow: "0 12px 38px #03071288",
        }}>H</div>
        <div>
          <h1 style={{ margin: 0, fontSize: 18, fontWeight: 650, letterSpacing: "-.025em" }}>HébergTonServ</h1>
          <p style={{ margin: "5px 0 0", color: "#9aa9bd", fontSize: 12 }}>Préparation de votre espace</p>
        </div>
        <div aria-label="Chargement" role="status" style={{ display: "flex", gap: 5, marginTop: 4 }}>
          {[0, 1, 2].map((dot) => <span key={dot} style={{
            width: 5, height: 5, borderRadius: "50%", background: "#60a5fa", opacity: .45 + dot * .18,
          }} />)}
        </div>
      </section>
    </main>
  );
}

// Keep the initial entry small; Monaco and the application graph are only
// requested after React commits the loading surface.
const App = React.lazy(async () => {
  await import("@/lib/monaco-workers");
  return import("./App");
});
const TaskManagerWindow = React.lazy(async () => {
  // The detached task view formerly inherited these styles from the eager App import.
  await Promise.all([
    import("./App.css"),
    import("./theme-presets.css"),
    import("./welcome-motion.css"),
    import("./desktop-polish.css"),
    import("./desktop-next.css"),
    import("./shadcn-style-modes.css"),
  ]);
  return import("./pages/TaskManagerWindow");
});

class StartupErrorBoundary extends React.Component<React.PropsWithChildren, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <main style={{ minHeight: "100vh", display: "grid", placeItems: "center", background: "#0b1220", color: "#f8fafc", fontFamily: "system-ui, sans-serif" }}>
        <section role="alert" style={{ textAlign: "center", padding: 24 }}>
          <h1>Impossible de charger l’interface</h1>
          <p>Réessayez le chargement de l’application.</p>
          <button type="button" onClick={() => window.location.reload()}>Réessayer</button>
        </section>
      </main>
    );
  }
}

function StartupGate() {
  const taskWindow = new URLSearchParams(window.location.search).get("view") === "tasks";
  const [started, setStarted] = React.useState(false);

  React.useEffect(() => {
    setStarted(true);
  }, []);

  if (!started) return <StartupSplash />;
  return (
    <StartupErrorBoundary>
      <React.Suspense fallback={<StartupSplash />}>
        {taskWindow ? <TaskManagerWindow /> : <App />}
      </React.Suspense>
    </StartupErrorBoundary>
  );
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <StartupGate />
  </React.StrictMode>,
);
