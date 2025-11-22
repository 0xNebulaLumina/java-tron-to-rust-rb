I encouter this when running rust-tron node:
```
2025-11-22T04:37:26.282881Z  INFO tron_p2p_tron_compat::handlers: Received HELLO from 32332e3232372e3232312e39343a3333313032: version=11111
2025-11-22T04:37:26.283031Z  INFO tron_p2p_tron_compat::handlers: Genesis block ID mismatch from f59aab1d3e62c1cd207545d6cdfdf86cbd227dd0314b23c9675d3cef1240efa322ca6dbbd2edd09e173a64bfe66f11cf876c7722de48b340745effdd68e6aadf: expected [60, 156, 245, 186, 242, 235, 208, 128, 127, 50, 151, 81, 46, 219, 227, 211, 159, 208, 137, 163, 177, 255, 9, 99, 255, 222, 22, 62, 174, 40, 76, 145], got [0, 0, 0, 0, 0, 0, 0, 0, 30, 191, 136, 80, 138, 3, 134, 92, 113, 212, 82, 226, 95, 77, 81, 25, 65, 150, 161, 210, 43, 102, 83, 220]
2025-11-22T04:37:26.283134Z ERROR tron_p2p_tron_compat::tcp_transport: Error handling message from 32332e3232372e3232312e39343a3333313032: Protocol error: Incompatible chain: genesis block ID mismatch
```

I believe our genesis is not correct.

help me debug and fix. can add more logs if needed.

you will read the rust codes and related java codes to understand the issue.

btw, java-tron use a config as @main_net_config.conf

---

