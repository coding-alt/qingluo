import { Box, IconButton, List, ListItemButton, ListItemIcon, ListItemText, Switch, Tooltip, Typography } from "@mui/material";
import HomeRoundedIcon from "@mui/icons-material/HomeRounded";
import HistoryRoundedIcon from "@mui/icons-material/HistoryRounded";
import SettingsRoundedIcon from "@mui/icons-material/SettingsRounded";
import GraphicEqRoundedIcon from "@mui/icons-material/GraphicEqRounded";
import MenuOpenRoundedIcon from "@mui/icons-material/MenuOpenRounded";
import { useTheme } from "@mui/material/styles";
import { useState } from "react";
import { useApp, type PageKey } from "../store";

const ITEMS: { key: PageKey; label: string; icon: React.ReactNode }[] = [
  { key: "home", label: "首页", icon: <HomeRoundedIcon /> },
  { key: "history", label: "历史", icon: <HistoryRoundedIcon /> },
  { key: "settings", label: "设置", icon: <SettingsRoundedIcon /> },
];

export function Rail() {
  const theme = useTheme();
  const t = theme.tokens;
  const page = useApp((s) => s.page);
  const setPage = useApp((s) => s.setPage);
  const liveActive = useApp((s) => s.liveActive);
  const toggleLive = useApp((s) => s.toggleLive);
  const [open, setOpen] = useState(true);
  const width = open ? 204 : 76;
  return (
    <Box component="nav" aria-label="主导航" sx={{ width, flexShrink: 0, transition: "width 240ms cubic-bezier(0.2,0,0,1)", bgcolor: t.surface, borderRight: `1px solid ${t.outlineVariant}`, display: "flex", flexDirection: "column", py: 1.5, px: 1.25, overflow: "hidden" }}>
      <List sx={{ p: 0, display: "flex", flexDirection: "column", gap: 0.5 }}>
        {ITEMS.map((it) => {
          const selected = page === it.key;
          return (
            <Tooltip key={it.key} title={open ? "" : it.label} placement="right">
              <ListItemButton selected={selected} onClick={() => setPage(it.key)} sx={{ height: 50, px: open ? 1.5 : 0, justifyContent: open ? "flex-start" : "center", gap: 1.5, "&.Mui-selected:hover": { bgcolor: t.secondaryContainer } }}>
                <ListItemIcon sx={{ minWidth: 0, color: selected ? t.onSecondaryContainer : t.onSurfaceVariant, display: "flex", justifyContent: "center" }}>{it.icon}</ListItemIcon>
                {open && <ListItemText primary={it.label} slotProps={{ primary: { sx: { fontWeight: selected ? 700 : 550, fontSize: 14.5, color: selected ? t.onSecondaryContainer : t.onSurface } } }} />}
              </ListItemButton>
            </Tooltip>
          );
        })}
      </List>
      <Box sx={{ flex: 1 }} />
      <Box sx={{ display: "flex", flexDirection: "column", gap: 1, px: open ? 1 : 0, alignItems: open ? "stretch" : "center" }}>
        <Tooltip title={liveActive ? "关闭实时对话" : "开启实时对话"}>
          <Box sx={{ display: "flex", alignItems: "center", justifyContent: open ? "space-between" : "center", flexDirection: open ? "row" : "column", gap: 0.5, p: 1, borderRadius: "16px", bgcolor: liveActive ? t.primaryContainer : t.surfaceContainer, color: liveActive ? t.onPrimaryContainer : t.onSurface }}>
            {open && (
              <Box sx={{ display: "flex", alignItems: "center", gap: 0.75 }}>
                <GraphicEqRoundedIcon sx={{ fontSize: 18, color: liveActive ? t.primary : t.onSurfaceVariant }} />
                <Typography sx={{ fontSize: 13, fontWeight: 700 }}>实时对话</Typography>
              </Box>
            )}
            <Switch size="small" checked={liveActive} onChange={() => void toggleLive()} inputProps={{ "aria-label": "实时对话" }} />
          </Box>
        </Tooltip>
        <Tooltip title={open ? "收起" : "展开"} placement="right">
          <IconButton size="small" onClick={() => setOpen(!open)} aria-label={open ? "收起导航" : "展开导航"} sx={{ alignSelf: "center", color: t.onSurfaceVariant }}>
            <MenuOpenRoundedIcon sx={{ transform: open ? "none" : "rotate(180deg)", transition: "transform 240ms" }} />
          </IconButton>
        </Tooltip>
      </Box>
    </Box>
  );
}
