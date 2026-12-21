import { createTheme, type Theme } from "@mui/material/styles";
import type { AppConfig } from "./types";

export type SeedKey = AppConfig["seed"];
export type ThemeMode = "light" | "dark";

export interface Tokens {
  mode: ThemeMode;
  seed: SeedKey;
  primary: string;
  primaryHover: string;
  primaryPressed: string;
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

type SeedPalette = [primary: string, primaryHover: string, primaryPressed: string, primaryContainer: string, onPrimaryContainer: string];

// 腾讯 TDesign 色板：品牌蓝 #0052D9，灰色层级来自 gray-1..gray-10，语义色取 error/warning/success 的中明度色阶。
const SEEDS: Record<SeedKey, { light: SeedPalette; dark: SeedPalette; gradient: string }> = {
  blue: {
    light: ["#0052D9", "#366EF4", "#003CAB", "#EAF2FF", "#003CAB"],
    dark: ["#4582E6", "#5E97EE", "#2F6FD6", "#1C2B42", "#A9C6F7"],
    gradient: "linear-gradient(135deg, #0052D9 0%, #366EF4 100%)",
  },
  green: {
    light: ["#00A870", "#2BB47F", "#008760", "#E8F8EF", "#007A52"],
    dark: ["#3BB98A", "#55C99D", "#2A9D72", "#183A2E", "#8FDEC0"],
    gradient: "linear-gradient(135deg, #00A870 0%, #2BB47F 100%)",
  },
  purple: {
    light: ["#6A57D5", "#8A78EA", "#5341B5", "#EFECFC", "#4B3AA8"],
    dark: ["#9A8AF0", "#B0A2F5", "#7A68E0", "#2A2545", "#CFC6FF"],
    gradient: "linear-gradient(135deg, #6A57D5 0%, #8A78EA 100%)",
  },
  orange: {
    light: ["#E37318", "#EB8B3E", "#BE5A00", "#FFF1E9", "#9A4A00"],
    dark: ["#F2994A", "#F5AE6E", "#D97F30", "#3D2A19", "#FFD1A8"],
    gradient: "linear-gradient(135deg, #E37318 0%, #EB8B3E 100%)",
  },
};

// 语义色不随主题色偏移：确认/警告统一使用 TDesign warning-6，成功 success-6，错误 error-6。
const WARNING = { light: ["#E37318", "#FFF1E9"], dark: ["#F2994A", "#3D2A19"] } as const;
const ERROR = { light: ["#D54941", "#FFF0ED", "#AD352F"], dark: ["#F27B74", "#3B1D1B", "#FFC9C4"] } as const;
const SUCCESS = { light: ["#2BA471", "#E3F9E9"], dark: ["#4FC08D", "#1B3A2C"] } as const;

export function buildTokens(mode: ThemeMode, seed: SeedKey): Tokens {
  const [primary, primaryHover, primaryPressed, primaryContainer, onPrimaryContainer] = SEEDS[seed][mode];
  const warning = WARNING[mode];
  const error = ERROR[mode];
  const success = SUCCESS[mode];
  if (mode === "light") {
    return {
      mode, seed, primary, primaryHover, primaryPressed, onPrimary: "#FFFFFF", primaryContainer, onPrimaryContainer,
      gradient: SEEDS[seed].gradient,
      // 选中态使用品牌浅色底，文字/图标使用品牌蓝（TDesign 菜单选中规范）
      secondaryContainer: "#EAF2FF", onSecondaryContainer: "#0052D9",
      // 页面背景 gray-1，容器/卡片为纯白
      surface: "#F3F4F6", surfaceDim: "#E7E8EB", surfaceContainerLowest: "#FFFFFF", surfaceContainerLow: "#FFFFFF",
      surfaceContainer: "#F7F8FA", surfaceContainerHigh: "#F2F3F5", surfaceContainerHighest: "#E7E8EB",
      onSurface: "#1D2129", onSurfaceVariant: "#4E5969", outline: "#86909C", outlineVariant: "#E5E6EB",
      error: error[0], onError: "#FFFFFF", errorContainer: error[1], onErrorContainer: error[2],
      tertiary: warning[0], tertiaryContainer: warning[1],
      success: success[0], successContainer: success[1], scrim: "rgba(0,0,0,0.45)",
    };
  }
  return {
    mode, seed, primary, primaryHover, primaryPressed, onPrimary: "#FFFFFF", primaryContainer, onPrimaryContainer,
    gradient: SEEDS[seed].gradient,
    secondaryContainer: primaryContainer, onSecondaryContainer: onPrimaryContainer,
    // 暗色：页面 #181818，卡片 #242424，浮层 #2C2C2C
    surface: "#181818", surfaceDim: "#111111", surfaceContainerLowest: "#1E1E1E", surfaceContainerLow: "#242424",
    surfaceContainer: "#242424", surfaceContainerHigh: "#2C2C2C", surfaceContainerHighest: "#383838",
    onSurface: "#EBEBEB", onSurfaceVariant: "#A6A6A6", outline: "#7A7A7A", outlineVariant: "#383838",
    error: error[0], onError: "#FFFFFF", errorContainer: error[1], onErrorContainer: error[2],
    tertiary: warning[0], tertiaryContainer: warning[1],
    success: success[0], successContainer: success[1], scrim: "rgba(0,0,0,0.6)",
  };
}

export const FONT_SANS = '"PingFang SC", "HarmonyOS Sans SC", "Microsoft YaHei UI", "Microsoft YaHei", "Noto Sans SC", system-ui, sans-serif';
export const FONT_MONO = '"SF Mono", "Cascadia Mono", ui-monospace, Menlo, Consolas, monospace';

export function buildTheme(mode: ThemeMode, seed: SeedKey): Theme {
  const t = buildTokens(mode, seed);
  const dark = mode === "dark";
  const menuShadow = dark ? "0 6px 24px rgba(0,0,0,0.45)" : "0 4px 16px rgba(0,0,0,0.10)";
  return createTheme({
    tokens: t,
    palette: {
      mode,
      primary: { main: t.primary, contrastText: t.onPrimary, light: t.primaryHover, dark: t.primaryPressed },
      secondary: { main: t.onSecondaryContainer, contrastText: t.secondaryContainer },
      error: { main: t.error, contrastText: t.onError },
      warning: { main: t.tertiary, contrastText: "#FFFFFF" },
      success: { main: t.success, contrastText: "#FFFFFF" },
      info: { main: t.primary, contrastText: t.onPrimary },
      background: { default: t.surface, paper: t.surfaceContainerLow },
      text: { primary: t.onSurface, secondary: t.onSurfaceVariant },
      divider: t.outlineVariant,
    },
    // TDesign 圆角：常用 3/6/9/12px。卡片/弹层 12px，按钮/输入框/标签 6px，胶囊 999px 仅用于圆形按钮与开关。
    shape: { borderRadius: 8 },
    typography: {
      fontFamily: FONT_SANS,
      h1: { fontSize: 22, fontWeight: 600, letterSpacing: "0", lineHeight: 1.35 },
      h2: { fontSize: 20, fontWeight: 600, lineHeight: 1.4 },
      h3: { fontSize: 16, fontWeight: 600, lineHeight: 1.45 },
      h4: { fontSize: 14, fontWeight: 600, lineHeight: 1.5 },
      body1: { fontSize: 14, lineHeight: 1.6 },
      body2: { fontSize: 13, lineHeight: 1.55 },
      caption: { fontSize: 12, lineHeight: 1.5 },
      button: { textTransform: "none", fontWeight: 500, fontSize: 14 },
    },
    transitions: { create: () => "all 200ms cubic-bezier(0.38, 0, 0.24, 1)" },
    components: {
      MuiCssBaseline: { styleOverrides: { body: { WebkitFontSmoothing: "antialiased", textRendering: "optimizeLegibility", color: t.onSurface } } },
      MuiButton: {
        defaultProps: { disableElevation: true },
        styleOverrides: {
          root: {
            borderRadius: 6, paddingInline: 16, minHeight: 36, fontWeight: 500, boxShadow: "none",
            transition: "background-color 160ms, border-color 160ms, color 160ms",
          },
          sizeSmall: { minHeight: 30, paddingInline: 12, fontSize: 13 },
          contained: { backgroundColor: t.primary, color: t.onPrimary, "&:hover": { backgroundColor: t.primaryHover }, "&:active": { backgroundColor: t.primaryPressed }, "&.Mui-disabled": { backgroundColor: t.primary, opacity: 0.4, color: t.onPrimary } },
          outlined: { borderColor: t.outlineVariant, color: t.onSurface, "&:hover": { borderColor: t.primary, color: t.primary, backgroundColor: t.primaryContainer }, "&.Mui-disabled": { borderColor: t.outlineVariant, color: t.outline } },
          text: { color: t.primary, "&:hover": { backgroundColor: t.primaryContainer } },
        },
      },
      MuiIconButton: {
        styleOverrides: {
          root: { borderRadius: 6, color: t.onSurfaceVariant, transition: "background-color 160ms, color 160ms", "&:hover": { backgroundColor: t.surfaceContainerHigh, color: t.onSurface } },
        },
      },
      MuiCard: {
        defaultProps: { elevation: 0 },
        styleOverrides: {
          root: { borderRadius: 12, backgroundImage: "none", border: `1px solid ${t.outlineVariant}`, backgroundColor: t.surfaceContainerLow, boxShadow: "none" },
        },
      },
      MuiPaper: { styleOverrides: { rounded: { borderRadius: 12 } } },
      MuiDialog: {
        styleOverrides: {
          paper: { borderRadius: 12, backgroundColor: t.surfaceContainerLowest, backgroundImage: "none", border: `1px solid ${t.outlineVariant}`, boxShadow: menuShadow },
        },
      },
      MuiOutlinedInput: {
        styleOverrides: {
          root: {
            borderRadius: 6, backgroundColor: t.surfaceContainerLowest, fontSize: 14,
            "&:hover .MuiOutlinedInput-notchedOutline": { borderColor: t.primary },
            "&.Mui-focused .MuiOutlinedInput-notchedOutline": { borderColor: t.primary, borderWidth: 1 },
          },
          notchedOutline: { borderColor: t.outlineVariant, transition: "border-color 160ms" },
          input: { "&::placeholder": { color: t.outline, opacity: 1 } },
        },
      },
      MuiTextField: { defaultProps: { variant: "outlined", size: "small" } },
      MuiFormHelperText: { styleOverrides: { root: { marginLeft: 2, fontSize: 12, color: t.onSurfaceVariant } } },
      MuiChip: {
        styleOverrides: {
          root: ({ ownerState, theme }) => {
            const isDark = theme.palette.mode === "dark";
            const tones: Record<string, { bg: string; fg: string }> = {
              default: { bg: t.surfaceContainerHigh, fg: t.onSurfaceVariant },
              primary: { bg: t.primaryContainer, fg: isDark ? t.onPrimaryContainer : t.primary },
              success: { bg: isDark ? "#1B3A2C" : "#E3F9E9", fg: isDark ? "#7FD6B2" : "#008858" },
              warning: { bg: isDark ? "#3D2A19" : "#FFF1E9", fg: isDark ? "#F5B477" : "#BE5A00" },
              error: { bg: isDark ? "#3B1D1B" : "#FFF0ED", fg: isDark ? "#F5A39E" : "#C03932" },
              info: { bg: t.primaryContainer, fg: isDark ? t.onPrimaryContainer : t.primary },
            };
            const tone = tones[String(ownerState.color || "default")] || tones.default;
            const outlined = ownerState.variant === "outlined";
            return {
              borderRadius: 6, fontWeight: 500, height: 24, fontSize: 12,
              ...(outlined
                ? { backgroundColor: "transparent", color: t.onSurfaceVariant, borderColor: t.outlineVariant }
                : { backgroundColor: tone.bg, color: tone.fg }),
              "& .MuiChip-label": { paddingInline: 8 },
              "& .MuiChip-icon": { color: "inherit", marginLeft: 6 },
            };
          },
        },
      },
      MuiTooltip: {
        styleOverrides: {
          tooltip: { borderRadius: 6, fontSize: 12, padding: "6px 10px", backgroundColor: dark ? "#EBEBEB" : "#1D2129", color: dark ? "#1D2129" : "#FFFFFF", boxShadow: menuShadow },
          arrow: { color: dark ? "#EBEBEB" : "#1D2129" },
        },
      },
      MuiSwitch: {
        styleOverrides: {
          root: { padding: 8 },
          switchBase: { "&.Mui-checked": { color: "#FFFFFF" } },
          track: { borderRadius: 999 },
        },
      },
      MuiListItemButton: {
        styleOverrides: {
          root: {
            borderRadius: 8, transition: "background-color 160ms, color 160ms",
            "&:hover": { backgroundColor: t.surfaceContainerHigh },
            "&.Mui-selected": { backgroundColor: t.secondaryContainer, color: t.onSecondaryContainer },
            "&.Mui-selected:hover": { backgroundColor: t.secondaryContainer },
          },
        },
      },
      MuiMenu: {
        styleOverrides: {
          paper: { borderRadius: 8, backgroundColor: t.surfaceContainerLowest, border: `1px solid ${t.outlineVariant}`, backgroundImage: "none", boxShadow: menuShadow },
          list: { padding: 4 },
        },
      },
      MuiMenuList: { defaultProps: { dense: true } },
      MuiMenuItem: {
        styleOverrides: {
          root: { borderRadius: 4, fontSize: 14, minHeight: 32, "&:hover": { backgroundColor: t.surfaceContainerHigh }, "&.Mui-selected": { backgroundColor: t.primaryContainer, color: t.primary } },
        },
      },
      MuiAlert: {
        styleOverrides: {
          root: { borderRadius: 8, fontSize: 13.5, alignItems: "center", padding: "8px 14px" },
          icon: { padding: "4px 0" },
          message: { padding: "6px 0" },
        },
      },
      MuiDialogTitle: { styleOverrides: { root: { fontSize: 18, fontWeight: 600, padding: "20px 24px 12px" } } },
      MuiDialogContent: { styleOverrides: { root: { padding: "8px 24px 16px" } } },
      MuiDialogActions: { styleOverrides: { root: { padding: "12px 24px 20px", gap: 8 } } },
      MuiLinearProgress: { styleOverrides: { root: { borderRadius: 999, height: 4, backgroundColor: t.surfaceContainerHighest }, bar: { borderRadius: 999 } } },
      MuiDivider: { styleOverrides: { root: { borderColor: t.outlineVariant } } },
      MuiToggleButtonGroup: {
        styleOverrides: {
          root: { gap: 0, borderRadius: 6, "& .MuiToggleButton-root": { marginLeft: 0 } },
          grouped: { "&:not(:first-of-type)": { borderLeftColor: t.outlineVariant }, "&:not(:last-of-type)": { borderRightColor: t.outlineVariant } },
        },
      },
      MuiToggleButton: {
        styleOverrides: {
          root: {
            borderRadius: 6, height: 32, paddingInline: 14, fontSize: 13, fontWeight: 500, textTransform: "none",
            color: t.onSurfaceVariant, borderColor: t.outlineVariant, backgroundColor: t.surfaceContainerLowest,
            "&:hover": { color: t.primary, backgroundColor: t.primaryContainer },
            "&.Mui-selected": { color: dark ? t.onPrimaryContainer : t.primary, backgroundColor: t.primaryContainer, borderColor: t.primary, "&:hover": { backgroundColor: t.primaryContainer } },
          },
        },
      },
      MuiSlider: { styleOverrides: { root: { color: t.primary, height: 4 }, thumb: { width: 14, height: 14, "&:hover, &.Mui-focusVisible": { boxShadow: `0 0 0 6px ${t.primary}22` } }, track: { border: "none" }, rail: { backgroundColor: t.surfaceContainerHighest, opacity: 1 } } },
      MuiRadio: { styleOverrides: { root: { color: t.outline, "&.Mui-checked": { color: t.primary } } } },
      MuiCheckbox: { styleOverrides: { root: { color: t.outline, "&.Mui-checked": { color: t.primary } } } },
      MuiFormControlLabel: { styleOverrides: { root: { marginLeft: 0, marginRight: 0 } } },
      MuiInputAdornment: { styleOverrides: { root: { color: t.onSurfaceVariant } } },
    },
  });
}
