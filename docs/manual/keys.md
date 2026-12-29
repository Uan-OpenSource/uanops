# Keys and tooltips

## Keys

- **F1**: this manual, on the page about the screen you are on. Press it again to go back.
- **F2**: tooltips on or off.
- **Alt** and the **left** or **right** arrow: back and forward. The back and forward buttons of a mouse do the same.
- **Ctrl K** or **/**: search for a project, a screen or something to do.
- **Tab** and **Enter**: go through the buttons and press one.
- **Esc**: close a list or leave the tooltips.

On a Mac, press **Command** where this manual says **Ctrl**, and **Option** for **Alt**. Only **Ctrl Tab** in the terminal stays the same, because **Command Tab** switches between apps.

## Where you are

The bar at the top shows the way to the page you are on, such as Projects, the project and its tab. Press a name to go there. The arrows before it go back to where you were, and forward again.

## What you can click

The pointer becomes a hand over everything that can be clicked, and it lights up. Actions have an outline. An underlined name opens that project. In a list, the whole line can be clicked.

## Copy

The icon with two sheets copies what it is beside: a folder, a commit, output, a vulnerability or a check that fails. On **Lint**, **Copy errors** copies every error with its files and lines, the project's folder and the command that checks it. That is enough for a coding agent or a colleague to start with.

UanOps only puts the text on your clipboard and sends it nowhere. In output, failed checks, browser errors and log entries it replaces the values in the project's `.env` files with their names, and hides the usual kinds of keys. It cannot recognise every secret, so look at the text before you share it.

## Tooltips

Rest the pointer on a button for a moment and it says what it does.

Press **F2** to explore a screen. Point at a button, a tab or a heading: it lights up a little and says at once what it does. Buttons still work as usual, so you can keep going while you read. Press **F2** again when you are done.

## Search or run

Press **Ctrl K** and type what you want in any order, for example:

- `tide start` to start the project Tidepool
- `check tide` to check its security
- `help override` to find a page of this manual

Go up and down with the arrow keys and press **Enter**.
