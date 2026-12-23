import { alpha, createTheme } from '@mui/material/styles';

declare module '@mui/material/styles' {
  interface TypeBackground { frame: string; muted: string }
  interface Palette { brandRed: { main: string }; tonal: { main: string; text: string } }
  interface PaletteOptions { brandRed?: { main: string }; tonal?: { main: string; text: string } }
}

/** Blue carries every action, red is the second brand colour (logo, scan progress, open points). */
export const theme = createTheme({
  cssVariables: { colorSchemeSelector: 'class' },
  colorSchemes: {
    light: {
      palette: {
        primary: { main: '#0B57C9', contrastText: '#FFFFFF' },
        brandRed: { main: '#D42A2A' },
        tonal: { main: '#DCE8FB', text: '#0A3F94' },
        background: { default: '#FFFFFF', paper: '#FFFFFF', frame: '#EFF3FA', muted: '#F5F7FB' },
        text: { primary: '#171B24', secondary: '#566072' },
        divider: '#E1E6EF',
        success: { main: '#187A3E' }, warning: { main: '#A15306' }, error: { main: '#B3261E' }, info: { main: '#0B57C9' },
      },
    },
    dark: {
      palette: {
        primary: { main: '#8DB8FF', contrastText: '#06285C' },
        brandRed: { main: '#FF7D77' },
        tonal: { main: '#1D3353', text: '#C6DBFF' },
        background: { default: '#161A21', paper: '#1B2029', frame: '#0E1116', muted: '#222833' },
        text: { primary: '#E9EDF5', secondary: '#A3ADBE' },
        divider: '#2B323E',
        success: { main: '#7FD79C' }, warning: { main: '#F5BE6B' }, error: { main: '#FFB4AB' }, info: { main: '#8DB8FF' },
      },
    },
  },
  shape: { borderRadius: 4 },
  typography: {
    fontFamily: '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif',
    h4: { fontFamily: '"Segoe UI Variable Display", "Segoe UI", sans-serif', fontSize: '1.625rem', fontWeight: 700, letterSpacing: '-0.015em', lineHeight: 1.2 },
    h5: { fontFamily: '"Segoe UI Variable Display", "Segoe UI", sans-serif', fontSize: '1.5rem', fontWeight: 650, letterSpacing: '-0.01em', lineHeight: 1.2 },
    h6: { fontSize: '0.9375rem', fontWeight: 650, lineHeight: 1.4 },
    subtitle2: { fontSize: '0.875rem', fontWeight: 600, lineHeight: 1.4 },
    body1: { fontSize: '0.875rem', lineHeight: 1.5 },
    body2: { fontSize: '0.8125rem', lineHeight: 1.45 },
    caption: { fontSize: '0.75rem', lineHeight: 1.4 },
    button: { textTransform: 'none', fontWeight: 600, letterSpacing: 0 },
  },
  transitions: {
    easing: { easeInOut: 'cubic-bezier(0.2, 0, 0, 1)', easeOut: 'cubic-bezier(0, 0, 0, 1)', easeIn: 'cubic-bezier(0.3, 0, 1, 1)', sharp: 'cubic-bezier(0.2, 0, 0, 1)' },
  },
  components: {
    MuiCssBaseline: {
      styleOverrides: (th) => ({
        'html, body, #root': { height: '100%', overflow: 'hidden' },
        body: { backgroundColor: th.vars.palette.background.frame, userSelect: 'none', cursor: 'default', fontVariantNumeric: 'tabular-nums' },
        '.selectable': { userSelect: 'text', cursor: 'text' },
        '@keyframes rise': { from: { opacity: 0, transform: 'translateY(6px)' } },
        '::-webkit-scrollbar': { width: 12, height: 12 },
        '::-webkit-scrollbar-thumb': { backgroundColor: th.vars.palette.divider, borderRadius: 8, border: '3px solid transparent', backgroundClip: 'content-box' },
        '::-webkit-scrollbar-thumb:hover': { backgroundColor: th.vars.palette.text.secondary },
        '@media (prefers-reduced-motion: reduce)': {
          '*, *::before, *::after': { transitionDuration: '0.01ms !important', animationDuration: '0.01ms !important' },
        },
      }),
    },
    MuiButtonBase: {
      styleOverrides: { root: ({ theme: th }) => ({ '&.Mui-focusVisible': { outline: `2px solid ${th.vars.palette.primary.main}`, outlineOffset: 2 } }) },
    },
    MuiButton: {
      defaultProps: { disableElevation: true },
      styleOverrides: {
        root: {
          borderRadius: 20, minHeight: 40, paddingInline: 20, whiteSpace: 'nowrap',
          variants: [{ props: { size: 'small' }, style: { minHeight: 32, paddingInline: 14, borderRadius: 16 } }],
        },
        outlined: ({ theme: th }) => ({ borderColor: th.vars.palette.divider }),
      },
    },
    MuiPaper: { defaultProps: { elevation: 0 }, styleOverrides: { root: { backgroundImage: 'none' } } },
    MuiCard: {
      styleOverrides: { root: ({ theme: th }) => ({ borderRadius: 16, border: `1px solid ${th.vars.palette.divider}` }) },
    },
    MuiTextField: { defaultProps: { size: 'small' } },
    MuiOutlinedInput: { styleOverrides: { root: { borderRadius: 12 } } },
    MuiSelect: { defaultProps: { size: 'small' } },
    MuiCheckbox: { defaultProps: { size: 'small' } },
    MuiChip: { styleOverrides: { root: { fontWeight: 550, borderRadius: 8 }, sizeSmall: { height: 22 } } },
    MuiToggleButtonGroup: { styleOverrides: { root: { borderRadius: 16 }, firstButton: { borderTopLeftRadius: 16, borderBottomLeftRadius: 16 }, lastButton: { borderTopRightRadius: 16, borderBottomRightRadius: 16 } } },
    MuiToggleButton: { styleOverrides: { root: { textTransform: 'none', paddingBlock: 5, paddingInline: 14, fontWeight: 600 } } },
    MuiTab: { styleOverrides: { root: { textTransform: 'none', fontWeight: 600, minHeight: 44, minWidth: 0 } } },
    MuiTabs: { styleOverrides: { root: { minHeight: 44 }, indicator: { height: 3, borderRadius: '3px 3px 0 0' } } },
    MuiDialog: { styleOverrides: { paper: ({ theme: th }) => ({ borderRadius: 24, border: `1px solid ${th.vars.palette.divider}` }) } },
    MuiDialogTitle: { styleOverrides: { root: { fontSize: '1.25rem', fontWeight: 650, padding: '24px 24px 8px' } } },
    MuiDialogActions: { styleOverrides: { root: { padding: '16px 24px 24px' } } },
    MuiAlert: { styleOverrides: { root: { borderRadius: 12, alignItems: 'center' } } },
    MuiTooltip: { defaultProps: { enterDelay: 400 }, styleOverrides: { tooltip: { fontSize: 12, borderRadius: 8, padding: '6px 10px' } } },
    MuiMenu: { styleOverrides: { paper: ({ theme: th }) => ({ borderRadius: 12, border: `1px solid ${th.vars.palette.divider}`, boxShadow: `0 8px 24px -6px ${alpha('#101828', 0.2)}` }) } },
    MuiLinearProgress: { styleOverrides: { root: { borderRadius: 4, height: 6 }, bar: { borderRadius: 4 } } },
  },
});
