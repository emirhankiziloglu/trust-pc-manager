import { createRoot } from 'react-dom/client';
import { CssBaseline, ThemeProvider } from '@mui/material';
import { theme } from '../theme';
import { Editor } from './Editor';

createRoot(document.getElementById('root')!).render(
  <ThemeProvider theme={theme} defaultMode="system">
    <CssBaseline />
    <Editor />
  </ThemeProvider>,
);
