# Getting started

UanOps keeps all your Node.js projects in one place. It starts and stops them, finds updates and known vulnerabilities, installs the fixes in the project's own folder, and checks that everything still works before you commit.

## Add your projects

1. Press **Add project**.
2. Say where the project lives: on this computer, or in a WSL distro.
3. Choose its folder. Name, port and commands are read from its `package.json`, and you can change them.

A folder with several projects in it works too. UanOps lists what it finds and you tick the ones you want.

If you already use UanOps inside a WSL distro, choose that distro and press **Copy project list**. Projects whose Git settings start programs are not added with the others: UanOps shows those settings, and you tick the folders you trust. One whose folder is gone or does not answer stays out, and you can copy the list again later.

## The first scan

Scans and checks run tools that are in the folder, so only add projects you trust. If a folder's Git settings start programs of their own, UanOps shows them and asks first. That is normal for settings you made yourself, but a folder from someone else can bring them along to run its code. In a list of projects, such a folder starts unticked.

If a project already has its packages, UanOps asks whether you installed them yourself, because it runs tools from them. Tick that for the projects you work on. For a list of projects it is one question. If a folder came from someone else with its packages in it, such as in a zip file, delete its `node_modules` folder first and let UanOps look again. Packages that Git keeps, or that are not installed yet, need no answer: UanOps does not run tools from them until you install.

New projects are scanned as soon as they are added. A scan reads which versions a project has and compares them with what is published. It changes nothing in the project.

## What to do next

- Open the [Dashboard](dashboard.md). **Needs attention** lists what to do, the most urgent first.
- Open a project and press **Check security** to look for known vulnerabilities again. See [Security](security.md).
- Install the fixes on the project's **Packages** tab. See [Updates](updates.md).

## If you are lost

Press **F2** to turn on tooltips. Point at a button, a tab or a heading and it tells you at once what it does. **F1** opens the page of this manual about the screen you are on.
