# src-tauri를 빌드할 수 없는 Linux 서버(webkit2gtk-4.1이 없는 배포판)용 검증 환경.
# Rust와 Node는 이미지에 넣지 않고 호스트 것을 마운트한다. 사용법은 run.sh 참고.
FROM ubuntu:24.04
RUN apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
      build-essential ca-certificates curl file git lld pkg-config \
      libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libssl-dev libxdo-dev \
      dbus-x11 fonts-nanum imagemagick xdotool xvfb \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /work
