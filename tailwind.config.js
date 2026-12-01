import colors from 'tailwindcss/colors';

// Brand blue (same values as Tailwind's `sky`).
const lumina = {
  50: '#f0f9ff',
  100: '#e0f2fe',
  200: '#bae6fd',
  300: '#7dd3fc',
  400: '#38bdf8',
  500: '#0ea5e9',
  600: '#0284c7',
  700: '#0369a1',
  800: '#075985',
  900: '#0c4a6e',
  950: '#082f49',
};

/** @type {import('tailwindcss').Config} */
export default {
  content: [
    "./index.html",
    "./src/**/*.{js,ts,jsx,tsx}",
  ],
  theme: {
    extend: {
      colors: {
        lumina,
        // The app's gray is `slate` (bluish). `dark` was already a copy of it.
        dark: colors.slate,
        // One gray and one blue for the whole app (docs/design/diseno-visual.md §2.1):
        // existing gray-*/blue-*/purple-* classes now paint the same tones as dark-*/lumina-*.
        gray: colors.slate,
        blue: lumina,
        purple: lumina,

        // Semantic tokens (§2.2). New and touched code uses these names.
        app: colors.slate[900],
        surface: {
          DEFAULT: colors.slate[800],
          raised: colors.slate[700],
          hover: colors.slate[600],
        },
        line: {
          DEFAULT: colors.slate[700],
          strong: colors.slate[500],
        },
        fg: {
          DEFAULT: '#ffffff',
          secondary: colors.slate[300],
          // Never on surface-raised or surface-hover (below 4.5:1 there): use fg-secondary.
          muted: colors.slate[400],
        },
        primary: {
          DEFAULT: lumina[700],
          hover: lumina[800],
        },
        accent: lumina[400],
        // Third-party brand colors (A-102)
        microsoft: '#00A4EF',
        focus: lumina[400],
        success: {
          DEFAULT: colors.green[400],
          solid: colors.green[700],
        },
        warning: colors.amber[400],
        danger: {
          DEFAULT: colors.red[300],
          solid: colors.red[600],
          'solid-hover': colors.red[700],
        },
      },
      zIndex: {
        sticky: '10',
        dropdown: '20',
        modal: '40',
        toast: '50',
      },
      fontFamily: {
        'minecraft': ['Mojangles', 'monospace'],
      }
    },
  },
  plugins: [],
  darkMode: 'class',
}
