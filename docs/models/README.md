# Models

How this repository turns option trades into volatilities and prices. These pages describe what the code does now, including its limits. Choices with a history are recorded in [`../adr/`](../adr/).

| Page | Content |
|---|---|
| [Volatility surfaces](volatility-surfaces.md) | Source data, the surface representations, who reads which, configuration |
| [Interpolation](interpolation.md) | Strikes, expiries, sticky models, missing data, known limits |

## In one paragraph

Volatility is implied from **traded prices** with Black-Scholes. The points form a surface by strike and expiry. A contract without a usable trade gets its volatility from that surface: first across strikes within an expiry, then across expiries, linearly in total variance.

Keep these pages in step with the code: a change to a rule described here updates the page in the same commit.
