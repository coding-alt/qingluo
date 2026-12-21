import { useEffect } from "react";
import { Box, Button, CircularProgress, Typography } from "@mui/material";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../store";
import { SimpleBar, TitleBar } from "../components/TitleBar";
import { Rail } from "../components/Rail";
import { ToastHost } from "../components/Toast";
import { VoiceDock } from "../components/VoiceDock";
import { Logo } from "../components/Logo";
import { Home } from "./Home";
import { History } from "./History";
import { Settings } from "./Settings";
import { Onboarding } from "./Onboarding";

export function MainApp() {
  const theme = useTheme();
  const t = theme.tokens;
  const init = useApp((s) => s.init);
  const ready = useApp((s) => s.ready);
  const error = useApp((s) => s.error);
  const page = useApp((s) => s.page);
  const onboarding = useApp((s) => s.onboarding);
  useEffect(() => { void init(); }, [init]);
  // 与 macOS 原生窗口一致：窗口本体透明，内容放在 12px 圆角的框里，四角透出桌面，不加外边框。
  const frame = {
    height: "100vh",
    display: "flex",
    flexDirection: "column",
    bgcolor: t.surface,
    color: t.onSurface,
    borderRadius: "10px",
    border: `1px solid ${t.outlineVariant}`,
    overflow: "hidden",
  } as const;
  if (!ready) {
    return (
      <Box sx={frame}>
        <SimpleBar />
        <Box sx={{ flex: 1, display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", gap: 2 }}>
          <Logo size={56} />
          <CircularProgress size={22} />
          <Typography sx={{ color: t.onSurfaceVariant, fontSize: 13.5 }}>正在启动…</Typography>
        </Box>
      </Box>
    );
  }
  if (error) {
    return (
      <Box sx={frame}>
        <SimpleBar />
        <Box sx={{ flex: 1, display: "flex", flexDirection: "column", alignItems: "center", justifyContent: "center", gap: 1.5, p: 4 }}>
          <Logo size={52} />
          <Typography variant="h2">轻落启动失败</Typography>
          <Typography sx={{ color: t.onSurfaceVariant, maxWidth: 520, textAlign: "center" }}>{error}</Typography>
          <Button variant="contained" onClick={() => window.location.reload()}>重试</Button>
        </Box>
      </Box>
    );
  }
  if (onboarding) {
    return (
      <Box sx={frame}>
        <TitleBar />
        <Onboarding />
      </Box>
    );
  }
  return (
    <Box sx={frame}>
      <TitleBar />
      <Box sx={{ flex: 1, display: "flex", minHeight: 0 }}>
        <Rail />
        <Box component="main" sx={{ flex: 1, minWidth: 0, minHeight: 0, display: "flex", flexDirection: "column", position: "relative" }}>
          {page === "home" && <Home />}
          {page === "history" && <History />}
          {page === "settings" && <Settings />}
          <VoiceDock />
        </Box>
      </Box>
      <ToastHost />
    </Box>
  );
}
