import styles from '../css/Footer.module.css';

export default function Footer() {
  return (
    <footer className={styles.footer}>
      <p>The projects here are other people&apos;s code, added by them and not checked by us. Run only what you trust.</p>
      <nav aria-label="More">
        <a href="https://sastadocker.bhavyadhanwani.dev">Get Sasta Docker</a>
        <a href="https://github.com/Bhavya-Dhanwani/DOCKER">GitHub</a>
      </nav>
    </footer>
  );
}
