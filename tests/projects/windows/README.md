# Demo projects for UanOps, for Windows

Nine invented projects to try UanOps on, without WSL. Nothing here matters: break it, update it, and put it back with `setup.cmd`.

Their packages are old and vulnerable on purpose. The servers only answer on this computer. Do not put them online.

## Set up

1. Unpack this into a folder of your own, such as `C:\OpsProjects`. Do it as the person who will use UanOps, not as administrator, or Git refuses to open the folders.
2. Install Node.js from nodejs.org and Git from git-scm.com. Open a new terminal afterwards.
3. For all nine projects, also install pnpm, Yarn and Bun:

       npm install -g corepack bun
       corepack enable --install-directory "%APPDATA%\npm"

   The second line is for a Command Prompt. In PowerShell, write `"$env:APPDATA\npm"` instead. Leave this step out to see what UanOps says when they are missing.
4. Run `setup.cmd`. It downloads the packages.
5. In UanOps, press **Add project** and give it this folder. It finds all nine.

| Folder | Package manager | Port | For trying |
|---|---|---|---|
| `tidepool-npm` | npm | 4101 | Updates, vulnerabilities, an override that is too wide |
| `lighthouse-pnpm` | pnpm workspace | 4102 | Packages in several folders |
| `harbor-yarn-classic` | Yarn 1 | 4103 | The old kind of `yarn.lock` |
| `kelp-yarn-modules` | Yarn 4, `node_modules` | 4104 | Newer Yarn |
| `coral-yarn-pnp` | Yarn 4, Plug'n'Play | 4105 | No `node_modules` |
| `sandbar-bun` | Bun | 4106 | Bun installs, tests and runs it |
| `shipwreck-npm` | npm | 4107 | A failing test, and a server that crashes after 20 seconds |
| `regatta-next` | npm, Next.js | 4108 | A browser error, and a Lint script that no longer works |
| `smuggler-npm` | npm | 4109 | A made-up key in a commit that is not pushed yet, for Gitleaks to find |

**Pushing** goes to a folder in `remotes`, not to GitHub.

**The key in `smuggler-npm`** is random and opens nothing. Turn on Gitleaks under **Settings > Security tools**, then press **Push** on the project's **Git** tab: UanOps holds the push back and shows where the key is. Another scanner on this computer may report it too.

## Put them back

    setup.cmd                  all of them
    setup.cmd sandbar-bun      only one

This throws away every change and commit since the start, here and in `remotes`. Stop the project in UanOps first.
