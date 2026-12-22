# The marketplace site

Next.js and MongoDB. People sign in with GitHub and add a link to their repository. It is listed at once. `docker try` reads the list from `/api/v1/apps`.

- Only links and texts are stored, never code. The site runs nobody's project
- Nobody approves anything. People can add only repositories of their own, or of an organization they publicly belong to, and everyone gets the newest code
- An admin can **lock** a project (everyone gets the commit of that moment, and its owner cannot change it), **hide** it (its name stays taken, so it cannot come back) or delete it
- Five reports from different people hide a project until an admin shows it again
- GitHub accounts younger than a week cannot add, like or report
- Sign-in asks GitHub for no permissions. No passwords or GitHub tokens are kept
- When the site is down, `docker try` uses the list on GitHub, then the one it came with

## Put it online

1. **Database.** On [MongoDB Atlas](https://cloud.mongodb.com) create a new project with a free cluster. Under Database Access add a user who may read and write only the database `marketplace`. Under Network Access allow `0.0.0.0/0`: Vercel has no fixed address, so the password is what protects it, let Atlas generate a long one. Copy the address under Connect, Drivers
2. **Vercel.** Add New, Project, choose the `DOCKER` repository and set Root Directory to `marketplace-web`. Under Domains add `marketplace.sastadocker.bhavyadhanwani.dev`
3. **GitHub sign-in.** On GitHub: Settings, Developer settings, OAuth Apps, New. Homepage: the address of the site. Callback: `https://marketplace.sastadocker.bhavyadhanwani.dev/api/auth/callback`. Create a client secret
4. **Settings.** In Vercel under Environment Variables fill in what [.env.example](.env.example) lists, then deploy again. Keys go there and nowhere else, never in a file of this repository
5. **First visit.** Sign in, open Admin, Settings, and press **Update them** to bring in the ready-made apps

`ADMIN_GITHUB_IDS` holds account numbers, not names: a GitHub name can change hands. `https://api.github.com/users/<name>` shows the number as `id`.

Vercel's free plan is for non-commercial use.

## Work on it

```sh
cp .env.example .env.local    # fill it in; a second OAuth App with http://localhost:3100/api/auth/callback
npm install
npm run dev                   # http://localhost:3100
npm test                      # links, names, texts
npm run build && MONGODB_URI=mongodb://localhost:27017 npm run e2e   # everything, with a stand-in for GitHub
```
