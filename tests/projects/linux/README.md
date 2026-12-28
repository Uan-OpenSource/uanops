# Demo projects for UanOps

Invented projects to try UanOps on. Nothing here matters: break it, update it, and put it back with `./reset.sh`.

Their packages are old and vulnerable on purpose. The servers only answer on this computer. Do not put them online.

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

**Pushing** goes to a folder in `remotes/`, not to GitHub.

**The key in `smuggler-npm`** is random and opens nothing. Turn on Gitleaks under **Settings > Security tools**, then press **Push** on the project's **Git** tab: UanOps holds the push back and shows where the key is. Another scanner on this computer may report it too.

## Set up

In WSL, unpack this into your home folder there, not under `/mnt/c`: from there everything is slow. Node.js, Git and curl have to be installed inside WSL, not only in Windows. For all nine projects, also install pnpm, Yarn and Bun, with a Node.js from nvm or similar:

```bash
npm install -g corepack bun
corepack enable
```

Leave that out to see what UanOps says when they are missing. Then install the packages:

```bash
./reset.sh
```

In UanOps, press **Add project**, choose the distro, and give it this folder. It finds all nine.

## Put them back

```bash
./reset.sh                  # all of them
./reset.sh sandbar-bun      # only one
```

This throws away every change and commit since the start, here and in `remotes/`. Stop the project in UanOps first.
