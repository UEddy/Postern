import { useEffect, useState } from "react";

type Theme = "light" | "dark";
const KEY = "postern.theme";

function current(): Theme {
  const set = document.documentElement.dataset.theme;
  if (set === "light" || set === "dark") return set;
  return matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark";
}

/**
 * Light or dark. The page follows the system until the visitor picks one;
 * the pick is kept in localStorage and applied before paint by a line in
 * each page's head.
 */
export function ThemeToggle() {
  const [theme, setTheme] = useState<Theme>("dark");
  useEffect(() => {
    setTheme(current());
    const mq = matchMedia("(prefers-color-scheme: light)");
    const on = () => setTheme(current());
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);
  const next: Theme = theme === "dark" ? "light" : "dark";
  return (
    <button
      className="theme-toggle"
      onClick={() => {
        document.documentElement.dataset.theme = next;
        try {
          localStorage.setItem(KEY, next);
        } catch {
          /* private mode: the pick lasts for this page */
        }
        setTheme(next);
      }}
      aria-label={`Switch to ${next} mode`}
      title={`Switch to ${next} mode`}
    >
      {/* An arch: open (outline) in dark mode, lit (filled) in light mode. */}
      <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
        <path d="M3 15 V7 A5 5 0 0 1 13 7 V15 Z" fill={theme === "light" ? "currentColor" : "none"} stroke="currentColor" strokeWidth="1.5" />
      </svg>
    </button>
  );
}
