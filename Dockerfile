FROM alpine:3.19

ARG TARGET

# The binary comes from the "Release Build" artifact for the commit being packaged (see
# main-docker.yml), not from the latest published release. ADD unpacks a local tar.gz.
ADD dist/redlib-${TARGET}.tar.gz /usr/local/bin/

RUN adduser --home /nonexistent --no-create-home --disabled-password redlib
USER redlib

# Tell Docker to expose port 8080
EXPOSE 8080

# Run a healthcheck every minute to make sure redlib is functional
HEALTHCHECK --interval=1m --timeout=3s CMD wget --spider -q http://localhost:8080/settings || exit 1

CMD ["redlib"]

