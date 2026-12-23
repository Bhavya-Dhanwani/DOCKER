import Copy from '../../../../shared/ui/jsx/Copy';
import styles from '../css/Init.module.css';

/** `docker init`: what it saves you, the command, and the three things it does. */
export default function Init() {
  return (
    <section id="new" className={styles.init} data-bright>
      <h2>Never write a Dockerfile again.</h2>
      <div className={styles.run}>
        <Copy command="docker init" big />
        <p>New in 1.0. Run it in your project's folder.</p>
      </div>
      <ul className={styles.does}>
        <li>
          <h3>Reads your project</h3>
          <p>Node.js, Python, PHP, Java, Go, Rust, .NET, Ruby and 8 more languages. Plain HTML too.</p>
        </li>
        <li>
          <h3>Checks the versions</h3>
          <p>It looks up support dates and known vulnerabilities before it picks one.</p>
        </li>
        <li>
          <h3>Writes all three files</h3>
          <p>Dockerfile, compose.yaml and .dockerignore, with your database included. Files you already have are kept.</p>
        </li>
      </ul>
    </section>
  );
}
