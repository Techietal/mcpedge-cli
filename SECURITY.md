# Report a security concern privately

**Private beta participants** — Reply directly to the individual who invited you. Check that only that person will receive the message. If the invitation was sent to a group or came from an automated address, ask the organizer for a one-to-one conversation without describing the problem.

**After public launch** — Sign in to GitHub and open [MCPedge security](https://github.com/Techietal/mcpedge-cli/security). Choose **Report a vulnerability** if available. If the button is missing, ask for a private contact without disclosing any details. Never put a finding in an issue, pull request, discussion, CI log, shared chat or beta feedback form.

## First message

Use the subject **MCPedge confidential report**. For a direct reply you can start with this short message.

> I noticed a possible security problem in MCPedge. Please confirm that this conversation is private and tell me how to share a sanitized example.

Wait for confirmation before sharing details by direct message. In a confirmed private channel or the GitHub vulnerability form, include only what is needed.

- MCPedge version, operating system and affected command
- Expected behavior, observed behavior and possible impact
- Whether data left the intended environment or a tool ran unexpectedly
- Minimal reproduction using invented names, dummy values and an authorized test system

Do not send credentials, private URLs, personal paths, raw traces, diagnostic reports or screenshots. Agree on a secure exchange first if sensitive evidence is essential. Stop the affected test. If a credential was exposed, notify its owner privately and follow the owner's revocation procedure.

## Maintainer response

1. Acknowledge privately. Confirm the audience and restrict access to the people handling the report. Keep identifying details out of normal issue tracking.
2. Prioritize credential exposure, unintended requests and unexpected tool execution. Pause affected distribution while assessing impact. Reproduce only with synthetic fixtures in isolation.
3. Review the fix and a regression case privately. Coordinate notifications with affected owners and the reporter. Close the loop privately before any public disclosure.

The current beta is the primary supported build. Older versions have no guaranteed backports. Before using live mode, inspect the configuration, keep tokens in environment variables and use only authorized tools that are safe to repeat.
