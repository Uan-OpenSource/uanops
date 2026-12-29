# Dependencies

**Dependencies** lists every package of every project, also those that come in through others.

- Type a name to find a package. `name@version` finds one version of it, for example when a bad release is in the news.
- Type a CVE or GHSA number to see which projects a vulnerability affects.
- Select a package to see which projects have it, in which version, and what the newest version is. **Indirect** means that another package brings it in.
- Tick projects and press **Update in** to update the package there. A box is only there when an update can be made now. Updates that have to be forced are on the project's own page.
- The filters show packages that differ between projects, or everything.

## Look for a vulnerability

Each project is in one of these groups:

- **Affected**: its last scan reports the vulnerability. Beside it is the version that fixes it. Plain fixes are ticked already.
- **Unknown**: the last scan cannot tell. It is missing, not complete, or older than the first report, or the version is one that is affected elsewhere. Scan the project again.
- **Not affected**: it has the package, in a version that the scan does not report.

UanOps only knows what your scans found. When no scan reports a number, that does not show that none of your projects is affected.

You can also press **Ctrl K** and type the name of a package or the number there. By command: `uanops packages find <name or number>`.

The list is as new as your last scans. Projects that are not scanned, or not completely, are named below it.
