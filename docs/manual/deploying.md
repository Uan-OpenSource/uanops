# Deploying

UanOps can show and make deployments on Vercel. It is off until you turn it on in **Settings**, under **Deploying**.

## What you need

- The `vercel` command, installed and signed in where the project lives. Run `vercel login` there once.
- A project folder that is linked. Run `vercel link` in it once.

UanOps uses that command and keeps no Vercel token itself.

## The Deploys tab

Linked projects have a **Deploys** tab with the latest deployments, each with its branch, commit and state.

- **Deploy a preview** sends the folder as it is now and gives you an address to try.
- **To production** replaces the live site. UanOps asks twice.

Both send the folder as it is, including changes you have not committed.

A push to a branch that Vercel watches also starts a deployment. You see it in the list after a moment.
