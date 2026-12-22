import 'server-only';

/** One environment variable; a clear error when it is not set. Read when needed, so that a build works without them. */
function need(name: string): string {
  const value = process.env[name];
  if (!value) throw new Error(`The environment variable ${name} is not set (see .env.example)`);
  return value;
}

export const config = {
  get mongoUri() {
    return need('MONGODB_URI');
  },
  get mongoDb() {
    return process.env.MONGODB_DB || 'marketplace';
  },
  get site() {
    return need('SITE_URL').replace(/\/+$/, '');
  },
  get githubId() {
    return need('GITHUB_CLIENT_ID');
  },
  get githubSecret() {
    return need('GITHUB_CLIENT_SECRET');
  },
  get admins() {
    return (process.env.ADMIN_GITHUB_IDS ?? '').split(',').map(Number).filter(Boolean);
  },
  // the tests put a stand-in here
  githubUrl: process.env.GITHUB_URL || 'https://github.com',
  githubApi: process.env.GITHUB_API_URL || 'https://api.github.com',
  officialApps: process.env.OFFICIAL_APPS_URL || 'https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/marketplace/apps.yaml',
};
