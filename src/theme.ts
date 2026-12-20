import { createTheme, type Theme } from "@mui/material/styles";
import type { AppConfig } from "./types";

export type SeedKey = AppConfig["seed"];
export type ThemeMode = "light" | "dark";

export interface Tokens {
  mode: ThemeMode;
  seed: SeedKey;
  primary: string;
  onPrimary: string;
  primaryContainer: string;
  onPrimaryContainer: string;
  gradient: string;
  secondaryContainer: string;
  onSecondaryContainer: string;
  surface: string;
  surfaceDim: string;
  surfaceContainerLowest: string;
  surfaceContainerLow: string;
  surfaceContainer: string;
  surfaceContainerHigh: string;
  surfaceContainerHighest: string;
  onSurface: string;
  onSurfaceVariant: string;
  outline: string;
  outlineVariant: string;
  error: string;
  onError: string;
  errorContainer: string;
  onErrorContainer: string;
  tertiary: string;
  tertiaryContainer: string;
  success: string;
  successContainer: string;
  scrim: string;
}

declare module "@mui/material/styles" {
  interface Theme {
    tokens: Tokens;
  }
  interface ThemeOptions {
    tokens?: Tokens;
  }
}

const SEEDS: Record<SeedKey, { light: [string, string, string, string, string]; dark: [string, string, string, string, string]; gradient: string }> = {
  blue: {
    light: ["#0B57D0", "#FFFFFF", "#D3E3FD", "#041E49", "#D3E3FD"],
    dark: ["#A8C7FA", "#062E6F", "#0842A0", "#D3E3FD", "#1B3A6B"],
    gradient: "linear-gradient(135deg, #0B57D0 0%, #1A73E8 52%, #6AA1FF 100%)",
  },
  green: {
    light: ["#006C4C", "#FFFFFF", "#B7F1D8", "#002116", "#C8EEDA"],
    dark: ["#6FDCB2", "#003825", "#00513A", "#B7F1D8", "#173F33"],
    gradient: "linear-gradient(135deg, #006C4C 0%, #0F9D6E 55%, #5FD8AA 100%)",
  },
  purple: {
    light: ["#6750A4", "#FFFFFF", "#EADDFF", "#21005D", "#EADDFF"],
    dark: ["#D0BCFF", "#381E72", "#4F378B", "#EADDFF", "#3B2D63"],
    gradient: "linear-gradient(135deg, #6750A4 0%, #8E6FD8 55%, #C3A8FF 100%)",
  },
  orange: {
    light: ["#A4420B", "#FFFFFF", "#FFDBC8", "#3A1700", "#FFDBC8"],
    dark: ["#FFB68F", "#5A2100", "#7A3208", "#FFDBC8", "#4A2A1A"],
    gradient: "linear-gradient(135deg, #B3541E 0%, #E3742F 55%, #FFB68F 100%)",
  },
};

export function buildTokens(mode: ThemeMode, seed: SeedKey): Tokens {
  const [primary, onPrimary, primaryContainer, onPrimaryContainer] = SEEDS[seed][mode];
  if (mode === "light") {
    return {
      mode, seed, primary, onPrimary, primaryContainer, onPrimaryContainer, gradient: SEEDS[seed].gradient,
      secondaryContainer: "#E8DEF8", onSecondaryContainer: "#1D192B",
      surface: "#FDFBFF", surfaceDim: "#DED8E1", surfaceContainerLowest: "#FFFFFF", surfaceContainerLow: "#F7F5FA",
      surfaceContainer: "#F2F0F5", surfaceContainerHigh: "#ECE9EF", surfaceContainerHighest: "#E6E3EA",
      onSurface: "#1B1B1F", onSurfaceVariant: "#45464F", outline: "#767680", outlineVariant: "#C6C6D0",
      error: "#BA1A1A", onError: "#FFFFFF", errorContainer: "#FFDAD6", onErrorContainer: "#410002",
      tertiary: "#005AC1", tertiaryContainer: "#D8E2FF", success: "#146C2E", successContainer: "#C4EED0", scrim: "rgba(20,20,24,0.42)",
    };
  }
  return {
    mode, seed, primary, onPrimary, primaryContainer, onPrimaryContainer, gradient: SEEDS[seed].gradient,
    secondaryContainer: "#4A4458", onSecondaryContainer: "#E8DEF8",
    surface: "#111318", surfaceDim: "#111318", surfaceContainerLowest: "#0C0E13", surfaceContainerLow: "#191C20",
    surfaceContainer: "#1D2024", surfaceContainerHigh: "#282A2F", surfaceContainerHighest: "#33353A",
    onSurface: "#E3E2E6", onSurfaceVariant: "#C5C6D0", outline: "#8F909A", outlineVariant: "#45464F",
    error: "#FFB4AB", onError: "#690005", errorContainer: "#93000A", onErrorContainer: "#FFDAD6",
    tertiary: "#B0C6FF", tertiaryContainer: "#2B4678", success: "#7ADB95", successContainer: "#0F5223", scrim: "rgba(0,0,0,0.6)",
  };
}

export const FONT_SANS = '"PingFang SC", "HarmonyOS Sans SC", "Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans SC", system-ui, sans-serif';
export const FONT_MONO = '"SF Mono", "Cascadia Mono", ui-monospace, Menlo, Consolas, monospace';

export function buildTheme(mode: ThemeMode, seed: SeedKey): Theme {
  const t = buildTokens(mode, seed);
  return createTheme({
    tokens: t,
    palette: {
      mode,
      primary: { main: t.primary, contrastText: t.onPrimary, light: t.primaryContainer },
      secondary: { main: t.onSecondaryContainer, contrastText: t.secondaryContainer },
      error: { main: t.error, contrastText: t.onError },
      success: { main: t.success },
      background: { default: t.surface, paper: t.surfaceContainerLow },
      text: { primary: t.onSurface, secondary: t.onSurfaceVariant },
      divider: t.outlineVariant,
    },
    // 圆角基准 12px。注意：MUI 的 sx `borderRadius: n` 会乘以 shape.borderRadius，
    // 因此各组件请直接写像素字符串（如 "12px"、"16px"），不要把数字当 px 用。
    // 文字容器最大 16px（Card/弹层），小徽标 6–10px，胶囊 999px 仅用于短按钮与单行开关。
    shape: { borderRadius: 12 },
    typography: {
      fontFamily: FONT_SANS,
      h1: { fontSize: 30, fontWeight: 700, letterSpacing: "-0.01em", lineHeight: 1.25 },
      h2: { fontSize: 24, fontWeight: 700, lineHeight: 1.3 },
      h3: { fontSize: 19, fontWeight: 650, lineHeight: 1.4 },
      h4: { fontSize: 16, fontWeight: 650, lineHeight: 1.45 },
      body1: { fontSize: 14.5, lineHeight: 1.65 },
      body2: { fontSize: 13, lineHeight: 1.6 },
      caption: { fontSize: 12, lineHeight: 1.5 },
      button: { textTransform: "none", fontWeight: 650, fontSize: 14 },
    },
    transitions: { create: () => "all 240ms cubic-bezier(0.2, 0, 0, 1)" },
    components: {
      MuiCssBaseline: { styleOverrides: { body: { WebkitFontSmoothing: "antialiased", textRendering: "optimizeLegibility" } } },
      MuiButton: { defaultProps: { disableElevation: true }, styleOverrides: { root: { borderRadius: 999, paddingInline: 18, minHeight: 38 }, sizeSmall: { minHeight: 32, paddingInline: 14 } } },
      MuiIconButton: { styleOverrides: { root: { borderRadius: 999 } } },
      MuiCard: { defaultProps: { elevation: 0 }, styleOverrides: { root: { borderRadius: 16, backgroundImage: "none", border: `1px solid ${t.outlineVariant}`, backgroundColor: t.surfaceContainerLow } } },
      MuiPaper: { styleOverrides: { rounded: { borderRadius: 16 } } },
      MuiDialog: { styleOverrides: { paper: { borderRadius: 20, backgroundColor: t.surfaceContainerHigh, backgroundImage: "none", border: `1px solid ${t.outlineVariant}` } } },
      MuiOutlinedInput: { styleOverrides: { root: { borderRadius: 10, backgroundColor: t.surfaceContainerLowest }, notchedOutline: { borderColor: t.outlineVariant } } },
      MuiTextField: { defaultProps: { variant: "outlined", size: "small" } },
      MuiChip: { styleOverrides: { root: { borderRadius: 8, fontWeight: 600, height: 30 }, filled: { backgroundColor: t.surfaceContainerHigh } } },
      MuiTooltip: { styleOverrides: { tooltip: { borderRadius: 10, fontSize: 12.5, padding: "8px 12px", backgroundColor: mode === "dark" ? "#E3E2E6" : "#303035", color: mode === "dark" ? "#1B1B1F" : "#FFFFFF" } } },
      MuiSwitch: { styleOverrides: { root: { padding: 8 } } },
      MuiListItemButton: { styleOverrides: { root: { borderRadius: 999, "&.Mui-selected": { backgroundColor: t.secondaryContainer, color: t.onSecondaryContainer } } } },
      MuiMenu: { styleOverrides: { paper: { borderRadius: 12, backgroundColor: t.surfaceContainerHigh, border: `1px solid ${t.outlineVariant}`, backgroundImage: "none" } } },
      MuiMenuList: { defaultProps: { dense: true } },
      MuiAlert: { styleOverrides: { root: { borderRadius: 12 } } },
      MuiDialogTitle: { styleOverrides: { root: { fontSize: 20, fontWeight: 700 } } },
      MuiLinearProgress: { styleOverrides: { root: { borderRadius: 999, height: 6, backgroundColor: t.surfaceContainerHighest }, bar: { borderRadius: 999 } } },
      MuiDivider: { styleOverrides: { root: { borderColor: t.outlineVariant } } },
    },
  });
}
