import { useEffect, useMemo } from "react";
import { createRoot } from "react-dom/client";
import { CssBaseline, ThemeProvider, useMediaQuery } from "@mui/material";
import "./styles.css";
import { buildTheme } from "./theme";
import { windowLabel } from "./api";
import { useApp } from "./store";
import { MainApp } from "./pages/MainApp";
import { Overlay } from "./pages/Overlay";
import { Confirm } from "./pages/Confirm";

const LABEL = windowLabel();

function Root() {
  const init = useApp((s) => s.init);
  const config = useApp((s) => s.config);
  const prefersDark = useMediaQuery("(prefers-color-scheme: dark)");
  useEffect(() => {
    document.body.dataset.window = LABEL;
    void init();
  }, [init]);
  const mode = config ? (config.theme === "system" ? (prefersDark ? "dark" : "light") : config.theme) : (prefersDark ? "dark" : "light");
  const theme = useMemo(() => buildTheme(mode, config?.seed || "blue"), [mode, config?.seed]);
  return (
    <ThemeProvider theme={theme}>
      <CssBaseline />
      {LABEL === "overlay" ? <Overlay /> : LABEL === "confirm" ? <Confirm /> : <MainApp />}
    </ThemeProvider>
  );
}

createRoot(document.getElementById("root")!).render(<Root />);
