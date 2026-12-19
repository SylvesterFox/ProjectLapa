import type { Config } from "tailwindcss";

export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        terminal: {
          background: "#10110F",
          secondary: "#171916",
          panel: "#1D211C",
          border: "#353A30",
          text: "#D8D8C8",
          muted: "#858A7D",
          accent: "#B5C77A",
          success: "#8EA66A",
          warning: "#D6A34C",
          danger: "#C65D50",
        },
      },
      fontFamily: {
        sans: ["Inter", "Segoe UI", "sans-serif"],
        mono: ["IBM Plex Mono", "Consolas", "monospace"],
      },
    },
  },
  plugins: [],
} satisfies Config;
