# Lint

Lint looks for mistakes in the code itself. A project that uses Biome has a **Lint** tab with everything Biome finds. The number on the tab is how many errors there are. UanOps looks when you open the project, and keeps looking while the tab is open.

## What Biome found

Each line is a rule, with how often it was broken. Errors make Lint fail. Warnings and hints do not.

1. Press a rule to see where it is in the code.
2. Press a place to open your editor at that line, and fix it there.
3. Press **Check again** to see the result at once.

If a rule does not suit the project, press **Make it a warning** or **Turn this rule off**. That is written in the project's `biome.json`. **Read about it** opens the page about the rule on Biome's site.

What you change is committed on the **Git** tab.

## Let an agent or a colleague fix it

**Copy errors** copies every error, **Copy all** also the warnings and hints, and **Copy** in an open rule only that one. Each has the files and lines, the project's folder and the command that checks the result. Paste it to a coding agent or into a message, and press **Check again** when it is done.

## When Lint cannot run

Next.js 16 removed `next lint`, so projects that still use it have a lint check that always fails. The same happens when the lint script runs ESLint and that is not installed. UanOps then shows **Lint cannot run** on the **Lint** and **Packages** tabs, and which other projects have it too. Commit or undo a waiting update first.

1. Choose the settings: those of another project of yours that uses Biome, or Biome's own.
2. Press **Set up Biome**. UanOps installs it, writes `biome.json` and the lint script, and runs your checks before and after.
3. Go through what Biome found.
4. Commit on the **Packages** tab, or undo to put everything back. That commit holds only the setup. What you changed in the code is committed on the **Git** tab.

If you do not want Lint in a project, press **Turn the check off**.

## What is not shown

UanOps shows what Biome finds when the lint script is like `biome lint app`. For ESLint and other tools it only says whether the lint script passes, when it installs updates.
