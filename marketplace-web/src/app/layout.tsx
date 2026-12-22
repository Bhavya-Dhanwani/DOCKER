import '@fontsource-variable/jetbrains-mono';
import type { Metadata, Viewport } from 'next';
import type { ReactNode } from 'react';
import Footer from '@/shared/ui/jsx/Footer';
import Header from '@/shared/ui/jsx/Header';
import Providers from '@/shared/ui/jsx/Providers';
import './globals.css';

export const metadata: Metadata = {
  title: { default: 'Sasta Docker Marketplace', template: '%s | Sasta Docker Marketplace' },
  description: 'Projects you start with one command. Nothing to clone, nothing to install, gone when you press Ctrl+C.',
};
export const viewport: Viewport = { themeColor: '#141416' };

export default function Layout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <body>
        <Providers>
          <Header />
          <main>{children}</main>
          <Footer />
        </Providers>
      </body>
    </html>
  );
}
