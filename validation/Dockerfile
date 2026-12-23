# OpenModelica with the Modelica Buildings Library, for validation/run-reference.mjs.
# A developer tool only: no part of it is shipped with or linked to the program.

# v1.26.3-minimal, the version Buildings 14.0.0 was tested with
FROM openmodelica/openmodelica@sha256:1e9a0cc66843883ed69fef22c8715a77d5e7f0e8c8940aeeb6f3bbaed2065cd2

# Fails if the package index ever points to other sources than these commits.
RUN cd /tmp \
  && echo 'updatePackageIndex(); installPackage(Buildings, "14.0.0", exactMatch = true); getErrorString();' > install.mos \
  && omc install.mos | tee install.log \
  && grep -q 'Buildings 14.0.0/.*SHA ad48324b74e9751e2e49dac5fe3c4dcb546755a2' install.log \
  && grep -q 'Modelica 4.1.0+maint.om/.*SHA 8df0769a9cee6ad04ddfff95faee64cd70f662ec' install.log \
  && rm install.mos install.log
