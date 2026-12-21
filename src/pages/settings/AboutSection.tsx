import { Box, Typography } from "@mui/material";
import { useTheme } from "@mui/material/styles";
import { useApp } from "../../store";
import { Logo } from "../../components/Logo";

export function AboutSection() {
  const theme = useTheme();
  const t = theme.tokens;
  const boot = useApp((s) => s.boot);
  return (
    <Box sx={{ display: "flex", flexDirection: "column", alignItems: "center", textAlign: "center", pt: 8 }}>
      <Logo size={68} />
      <Typography sx={{ fontSize: 22, fontWeight: 600, mt: 2 }}>轻落</Typography>
      <Typography sx={{ fontSize: 12.5, color: t.onSurfaceVariant, mt: 0.5 }}>版本 {boot?.version || "0.1.0"}</Typography>
      <Typography sx={{ fontSize: 14, color: t.onSurfaceVariant, mt: 2 }}>说一句话，小落替你在电脑上把事做完。</Typography>
      <Typography sx={{ fontSize: 12, color: t.outline, mt: 4 }}>© 2026 Qingluo · MIT License</Typography>
    </Box>
  );
}
