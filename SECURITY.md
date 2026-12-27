# Security

## Report a problem

**Do not open a public issue for something that could be used to attack people.** Report it privately:

- **On GitHub:** if this repository's **Security** tab has **Report a vulnerability**, use that. Only you and the maintainers see the report.
- **If you are testing UanOps before its release:** tell the person who sent it to you, in a private message.

Please include:

- the version (`uanops version`, or **Settings**), and whether it runs on Windows or Linux
- what someone could do with it, and what they need for that
- the steps, on an invented project if you can

Leave out real passwords, tokens and webhook addresses, also in screenshots and logs.

We will tell you whether we could repeat it and what we plan to do. This is a small project, so we do not promise a time. Please give us the chance to fix it before you publish it. We will name you in the changelog if you want that.

## Which versions get fixes

Only the newest one. A fix comes as a new version with the next number, and older versions are not changed.

## What to report

UanOps runs commands in your projects, reads their files and shows what they print. These are examples of what should never happen:

- Adding or looking at a folder runs code from it before you agreed.
- A project, package, web page or package registry makes UanOps run a command or change files outside what you asked for.
- A password from a `.env` file, an environment variable or a webhook address shows up in full in a log, a copied text or an assistant's answer.
- An assistant connected to UanOps changes something. It may only look.
- Housekeeping or **Undo** removes files it did not show you.
- Safe Chain is on for a project, and an install by UanOps goes around it.
- UanOps commits, pushes or deploys without being asked.

## What is not a flaw in UanOps

- **A project you trust can do what you can.** Starting, building, checking or updating it runs its code under your account, as `npm run dev` does.
- **Someone who already controls your account** can read UanOps's settings and change them.
- **A vulnerability in one of your own packages.** UanOps shows those; report them to the makers of the package.
- **A problem in CVE Lite, Safe Chain, npm or another tool UanOps runs.** Report it to that project. If the way UanOps uses the tool causes it, report it here.
- **A Windows warning about an unknown publisher.** The program is not signed yet. Compare its checksum as the [install guide](docs/manual/install.md) describes.

If you are not sure, report it privately.
