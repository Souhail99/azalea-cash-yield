# The keeper alone, for a machine that stays on. Build it from the root of the repository:
#   docker compose -f keeper-docker/compose.yml up -d --build
FROM python:3.13-slim-trixie
ARG STELLAR_CLI=30.0.1
ARG TARGETARCH=amd64
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && curl -fsSL -o /tmp/stellar.deb "https://github.com/stellar/stellar-cli/releases/download/v${STELLAR_CLI}/stellar-cli_${STELLAR_CLI}_${TARGETARCH}.deb" \
 && apt-get install -y --no-install-recommends /tmp/stellar.deb \
 && rm -rf /tmp/stellar.deb /var/lib/apt/lists/*
WORKDIR /app
COPY tools/stellar_cli.py tools/keeper.py tools/
COPY deployments/testnet.json deployments/
ENV STELLAR_CONFIG_HOME=/keys STELLAR_NO_UPDATE_CHECK=1 PYTHONUNBUFFERED=1
CMD ["python3", "tools/keeper.py"]
