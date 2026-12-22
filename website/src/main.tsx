import '@fontsource-variable/jetbrains-mono';
import { createRoot } from 'react-dom/client';
import LaunchPage from './features/launch/ui/jsx/LaunchPage';
import './index.css';

createRoot(document.getElementById('root')!).render(<LaunchPage />);
