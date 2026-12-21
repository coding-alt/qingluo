import { useTheme } from "@mui/material/styles";

/** 轻落's mark: a falling droplet with a small inner dot (小落). */
export function Logo({ size = 30, mono = false }: { size?: number; mono?: boolean }) {
  const theme = useTheme();
  const t = theme.tokens;
  const id = mono ? "ql-logo-mono" : "ql-logo-grad";
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-label="轻落" role="img">
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="1" y2="1">
          {mono ? (
            <>
              <stop offset="0%" stopColor={t.primary} />
              <stop offset="100%" stopColor={t.primary} />
            </>
          ) : (
            <>
              <stop offset="0%" stopColor={t.primary} />
              <stop offset="100%" stopColor={t.primaryHover} />
            </>
          )}
        </linearGradient>
      </defs>
      <rect x="2" y="2" width="60" height="60" rx="16" fill={`url(#${id})`} />
      <path d="M32 11 C 32 11, 16 29, 16 39 a 16 16 0 0 0 32 0 C 48 29, 32 11, 32 11 Z" fill="#FFFFFF" />
      <circle cx="32" cy="40" r="6" fill={mono ? t.primary : t.primary} />
      <circle cx="30" cy="38" r="2" fill="#FFFFFF" opacity="0.9" />
    </svg>
  );
}
