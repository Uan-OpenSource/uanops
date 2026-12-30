# Dashboard

The dashboard shows all projects at a glance. Press a number, a project or a line to go to the details.

## The numbers at the top

Running projects, vulnerabilities, updates, projects with uncommitted work, commits to push, and overrides. Press one to open its screen. Running, uncommitted, to push and unreachable open the list of projects with only the ones that were counted. **All** above the list shows every project again.

## All projects

Every project keeps its place, so a change stands out. A filled dot means it is running. A plain number is how many updates are waiting.

## Needs attention

A list of things to do, the most urgent first. Each line leads to the place where you can do it. A line about several projects opens the list with only those. **Show all** opens the rest when there are more than five.

**Missing** means that a program your projects need, such as pnpm, is not installed where they are. **Too old** is a Node.js that is older than a project asks for. Both lead to **Settings**, which says where to get it.

An archived project is in the list when its site is still online and has a serious vulnerability, when it could not be looked up for days, or when nobody said whether it is online. See [Backups and archives](backup.md).

## Running now

What is running, with its port, how long it has been running and its memory. **Open** shows the project in your browser and **Stop** ends it.

## The bottom row

- How busy the machine is that most of your projects are on.
- Updates by size: patch, minor and major.
- Updates applied in each of the last twelve weeks. Only updates made with UanOps count.
- Recent activity, the last few lines of [Logs](logs.md).

## Check security and Scan all

- **Check security** has CVE Lite look for known vulnerabilities in every project. It takes about a second for each.
- **Scan all** also looks for new versions and asks the package manager, so it takes longer.

Neither changes anything in your projects.
