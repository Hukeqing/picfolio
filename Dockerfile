FROM debian:trixie-slim
WORKDIR /app/picfolio
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*
RUN mkdir -p /data
ENV PICFOLIO_ENV=prod \
    PICFOLIO_STORAGE_ROOT=/data \
    PICFOLIO_LOGGING_DIR=logs
COPY picfolio/ ./
EXPOSE 4510
ENTRYPOINT ["./picfolio"]
