# Assistants

A coding assistant such as Claude Code can look at your projects through UanOps. Ask it "what is wrong with this project?" and it looks for itself, so you do not have to copy errors into it.

It is off until you add it to your assistant.

## Connect Claude Code

1. Open **Settings** in the sidebar and find **Assistants**.
2. Press the copy icon beside the place where you use Claude Code: in Windows, or in WSL.
3. Paste the command into a terminal there, and run it once.
4. Start a new session of Claude Code and ask it about a project.

To take it away again:

```
claude mcp remove --scope user uanops
```

Other assistants that know MCP can use it too. They need the program and one argument: `uanops mcp`. The assistant starts it by itself, so UanOps does not have to be open.

## What it can see

- Your projects: what runs, Git branch, uncommitted and unpushed work.
- Updates and vulnerabilities from the last scan, and what holds them back.
- Lint errors in projects with Biome, and errors from the browser.
- What a server printed, how checks went, and the activity log.

## What it cannot do

It only looks. It cannot start or stop anything, install updates, commit, push or deploy. It can suggest those, and you do them in UanOps. Your assistant's own abilities, such as editing files, are its own settings and have nothing to do with this.

## Secrets

What a server prints can contain secrets, and what an assistant reads is sent to the company behind it. UanOps therefore replaces the values in a project's `.env` files with their names, and also hides passwords in addresses and the usual forms of keys. If a `.env` file cannot be read, nothing is shown.

It cannot recognise every secret. If a server prints other private data, do not let an assistant read its output.
