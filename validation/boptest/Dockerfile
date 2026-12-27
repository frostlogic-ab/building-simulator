# BOPTEST 0.9.0 with one of its test cases, for validation/boptest/run-reference.mjs.
# A developer tool only: no part of it is shipped with or linked to the program.

# 20.04, as in BOPTEST. The test case needs its libgfortran4.
FROM ubuntu:20.04@sha256:8feb4d8ca5354def3d8fce243717141ce31e2c428701f6682bd2fafe15388214

RUN apt-get update \
  && apt-get install --yes --no-install-recommends ca-certificates curl git libgfortran4 \
  && rm -rf /var/lib/apt/lists/*

# Python with the versions that BOPTEST 0.9.0 asks for.
RUN curl --fail --silent --show-error --location --output /usr/local/bin/micromamba \
    https://github.com/mamba-org/micromamba-releases/releases/download/2.3.3-0/micromamba-linux-64 \
  && chmod +x /usr/local/bin/micromamba \
  && micromamba create --yes --quiet --prefix /python --channel conda-forge \
    python=3.11 pyfmi=2.14 numpy=2.1 pandas=2.2.3 requests pytz matplotlib-base \
  && micromamba clean --all --yes --quiet

# The commit of the tag v0.9.0. Only the framework and the one test case are fetched.
RUN git clone --quiet --filter=blob:none --no-checkout https://github.com/ibpsa/project1-boptest.git /boptest \
  && cd /boptest \
  && git sparse-checkout set --no-cone '/*.*' /data/ /forecast/ /kpis/ /testcases/singlezone_commercial_hydronic/ \
  && git checkout --quiet 9b1610bf7a108826bb3d22c72bffd2d71d7bb0a9

ENV PATH=/python/bin:$PATH PYTHONPATH=/boptest PYTHONUNBUFFERED=1
WORKDIR /boptest
