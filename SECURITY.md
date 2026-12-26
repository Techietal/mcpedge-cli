# Reporting a security concern

If you joined a private test, reply directly to the person who invited you. Check the recipients and avoid group replies. For public access, use **Security → Report a vulnerability** if the option is available on [the project security page](https://github.com/Techietal/mcpedge-cli/security). Otherwise ask a maintainer for a confidential channel without sharing details. Do not include findings in issues, pull requests or shared chats.

Use the subject “MCPedge confidential report”. Provide the version, platform, affected command, suspected impact and a minimal synthetic example if safe. Say whether unintended data exposure or a tool invocation occurred. Omit secrets, personal details, private endpoints, raw requests and reports. Agree on a secure exchange before sharing sensitive evidence.

Stop the affected test. If a real credential was exposed, notify its owner and follow the owner's revocation procedure. Never test someone else's service.

## Maintainer response

- Confirm receipt privately and restrict access to the people handling the report. Keep names and details out of normal tracking.
- Reproduce with synthetic fixtures in isolation. Prioritize credential exposure, unexpected tool calls and unintended network requests. Pause affected package distribution while assessing impact.
- Test the fix and a regression case. Coordinate any notification with affected owners and the reporter before disclosure. Close the loop privately.
- During the beta, assess the current candidate first. Older builds have no guaranteed backports. Before public launch establish and test a private reporting route that works without an invitation.

## Safe use

Inspect configuration files before enabling live checks. Keep tokens in environment variables. Only invoke a tool when it is authorized and safe to repeat. Reports may contain internal names and notes. Read [release safety](RELEASE-SAFETY.md) before distributing anything.
