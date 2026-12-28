# Security

Athena is in development. There are no supported stable releases or guaranteed security backports yet.

## Private reports

Use **Security → Report a vulnerability** on GitHub if available. Otherwise request a private contact channel without
posting reproduction details publicly. Include the affected revision, platforms, prerequisites, impact and a minimal
reproduction using synthetic identities. Never attach credentials, pairing material, addresses, device identifiers,
signing files or unredacted logs.

## What access means

- A shell grant gives the remote device the privileges of the account running the host. An ADB grant gives it the
  capabilities of Android debugging, including app installation and access to data available to ADB.
- Compare both screens during pairing. For a headless server, verify the public key over an independent trusted channel.
  Prefer a time-limited grant. If a device is lost, revoke access on each host and reload any standalone service.
- End-to-end encryption protects content, not traffic metadata or compromised devices. A relay can observe connection
  timing and volume. A profile name or picture is not proof of identity.
- An extension is somebody else's program. It runs in a sandbox and asks Athena for whatever it needs, and a right you switch
  on is worth what the programs it names can do on the device. Install one if you know where its file is from.
  [What keeps it apart](../docs/extensions.md#what-keeps-it-apart).
- The desktop service accepts same-user local callers. Protect the account and its state directory. Use a separate
  state directory and devices you own when testing.

See the [protocol](../docs/protocol.md) and [operating instructions](../docs/cli.md) for the controls available today.
