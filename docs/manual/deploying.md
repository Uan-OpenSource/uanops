# Deploying

UanOps can show and make deployments on Vercel. It is off until you turn it on in **Settings**, under **Deploying**.

## What you need

- The `vercel` command, installed and signed in where the project lives. Run `vercel login` there once.
- A project folder that is linked, so that UanOps knows which project on Vercel it belongs to. See below.

UanOps uses that command and keeps no Vercel token itself.

## Link a folder

A site can deploy from GitHub on every push without its folder being linked. The project's **Overview** then says **Not linked**.

1. Press **Link to Vercel**.
2. If you are in several teams, choose one. Projects with the same name as yours come first.
3. Press **Link** beside the right one. The **Deploys** tab appears.

This deploys nothing and makes no new project on Vercel. UanOps writes two small files in the folder `.vercel`, which Git ignores. `vercel link` works too, but it can also write your project's variables to `.env.local`, with a token among them.

If the project is not on Vercel, press **Not on Vercel**. In the project's **Settings**, **It is on Vercel** turns the message on again.

As a command, `uanops vercel link <project>` lists your projects on Vercel. Add a name from that list to link to it.

## The Deploys tab

Linked projects have a **Deploys** tab with the latest deployments, each with its branch, commit and state.

- **Deploy a preview** sends the folder as it is now and gives you an address to try.
- **To production** replaces the live site. UanOps asks twice.

Both send the folder as it is, including changes you have not committed.

A push to a branch that Vercel watches also starts a deployment. You see it in the list after a moment.
