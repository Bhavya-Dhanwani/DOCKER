# The marketplace of `docker try`

One command starts an app, nothing is installed, and Ctrl+C removes it with its data:

```sh
docker try              # the list
docker try n8n          # run one
docker try owner/repo   # run any GitHub repository, listed here or not
```

## Add your project

1. Check that it starts: `docker try your-name/your-repo`. It needs a compose file, a Dockerfile, Kubernetes files, or a language `docker init` knows
2. In its folder, run `docker try add`. It opens [the marketplace site](https://marketplace.sastadocker.bhavyadhanwani.dev/submit) with the form filled in
3. Sign in with GitHub and press **Add it**

It is listed at once, and nobody has to approve it. After that you only push to GitHub: people always get your newest code. To choose the moment yourself, link to a version: `your-name/your-repo#v1.0`.

You can add your own public repositories, and those of an organization you publicly belong to. Projects that harm people are taken off the list. The site itself is in [marketplace-web](../marketplace-web).

## The ready-made apps

[apps.yaml](apps.yaml) holds the apps we put together ourselves. The site copies it (Admin, Settings, Update them), and `docker try` falls back to it when the site does not answer. Better or new ones are welcome as a pull request.

```yaml
my-app:                             # small letters, digits and -
  what: What it does, in one line
  by: your name
  repo: your-name/your-repo         # or a branch: your-name/your-repo#v1.2, or a folder: your-name/your-repo#main:web
  open: 3000                        # only when several ports have a page: the program's own port
  note: Log in with demo / demo.    # optional, shown when it runs
```

For ready-made images, write a `compose:` part instead of `repo:`; the list has examples. The site takes only those from this file.

## What belongs on it

- It starts with `docker try <name>` alone, without settings that must be filled in first
- It needs no access to the computer: no privileged containers, no folders of the host, no `docker.sock`
- Its images exist for Intel and ARM

## Your own list

For a team, or to try a change: point `SASTA_MARKETPLACE` to a file or an address with the same format.
