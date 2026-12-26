# How MCPedge locates a difference

The operator specifies the order of the checkpoints. The program observes each path independently. It does not intercept a single request moving through the network.

~~~mermaid
flowchart TD
    A[Offline captures] --> C[Parse and validate]
    B[Live endpoints] --> D[Negotiate protocol]
    D --> E[Collect catalog pages]
    E --> C
    C --> F{Complete evidence?}
    F -->|No| G[Mark checkpoint unknown]
    F -->|Yes| H[Apply policy per checkpoint]
    H --> I[Compare adjacent observations]
    G --> J[Record gaps and known failures]
    I --> J
    J --> K[JSON findings]
    K --> L[Offline HTML report]
    K --> M[Verify against equivalent later evidence]
~~~

## Reading a result

In the [sample report](missing-search.html), the origin and middleware each advertise two tools. The public endpoint lacks a required name and falls below the count threshold. One catalog change violates two rules.

- When a failure already exists at the origin, there is no earlier observed boundary.
- A gap in evidence interrupts the comparison. Do not infer what happened inside the gap.
- Identical tool counts can hide different names. Require the names your integration needs.
- A visible name cannot establish permission to invoke it. A declared permission cannot establish successful execution.

## Choosing a comparison

| Question | Command | Control |
|---|---|---|
| Which expected tools disappeared? | `snapshot` and `check` | Review the baseline before adopting it |
| Where does a policy first fail? | `diagnose` | Keep identity, deployment and capture window equivalent |
| Did a result or stream change? | `analyze` or `compare` | Match workload and arguments |
| Did the repair introduce a new failure? | `verify` | Reuse the policy and checkpoint order |

Live checks require trusted configurations. Discovery does not call a tool. Performance tests using an explicit tool may have side effects. No command can prove that an endpoint behind an environment variable remained unchanged.

[Return to the CLI guide](../README.md)
