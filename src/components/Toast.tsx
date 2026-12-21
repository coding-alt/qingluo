import { Alert, Box, IconButton } from "@mui/material";
import CloseRoundedIcon from "@mui/icons-material/CloseRounded";
import { useApp } from "../store";

export function ToastHost() {
  const notices = useApp((s) => s.notices);
  const dismiss = useApp((s) => s.dismissNotice);
  return (
    <Box sx={{ position: "fixed", bottom: 24, left: "50%", transform: "translateX(-50%)", zIndex: 3000, display: "flex", flexDirection: "column", gap: 1, alignItems: "center", pointerEvents: "none", maxWidth: "min(560px, calc(100vw - 48px))" }}>
      {notices.map((n) => (
        <Alert
          key={n.id}
          severity={n.level === "error" ? "error" : n.level === "warn" ? "warning" : "info"}
          className="ql-fade-up"
          sx={{ pointerEvents: "auto", borderRadius: "8px", boxShadow: "0 6px 20px rgba(0,0,0,0.14)", alignItems: "center", py: 0.25, pr: 0.5, minWidth: 260 }}
          action={<IconButton size="small" onClick={() => dismiss(n.id)} aria-label="关闭提示"><CloseRoundedIcon fontSize="small" /></IconButton>}
        >
          {n.message}
        </Alert>
      ))}
    </Box>
  );
}
