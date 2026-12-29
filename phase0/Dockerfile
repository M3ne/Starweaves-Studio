FROM ruby:2.5

ENV CI=1

WORKDIR /cosmos

RUN git clone --depth 1 --branch v4.5.2 --single-branch \
      https://github.com/Ballaerospace/cosmos.git /cosmos

COPY phase0/Gemfile.phase0 /cosmos/Gemfile.phase0

RUN bundle install --gemfile Gemfile.phase0 --jobs 4 --retry 3

RUN gem install ruby-termios -v 0.9.6 --no-document \
      && gem build cosmos.gemspec \
      && gem install ./cosmos-0.0.0.gem --ignore-dependencies --no-document

COPY phase0/generate-baseline.rb /phase0/generate-baseline.rb
COPY phase0/inventory.rb /phase0/inventory.rb
COPY phase0/packet-model.rb /phase0/packet-model.rb
COPY phase0/system-meta.rb /phase0/system-meta.rb
COPY phase0/packet-diagnostics.rb /phase0/packet-diagnostics.rb
COPY phase0/configuration-diagnostics.rb /phase0/configuration-diagnostics.rb
COPY phase0/limits-diagnostics.rb /phase0/limits-diagnostics.rb
COPY phase0/limits-group-files.rb /phase0/limits-group-files.rb
COPY phase0/limits-group-target-order.rb /phase0/limits-group-target-order.rb
COPY phase0/target-filenames.rb /phase0/target-filenames.rb
COPY phase0/conversion-overrides.rb /phase0/conversion-overrides.rb
COPY phase0/xtce-basic.rb /phase0/xtce-basic.rb
COPY phase0/xtce-basic.xtce /phase0/xtce-basic.xtce
COPY phase0/xtce-command.rb /phase0/xtce-command.rb
COPY phase0/xtce-command.xtce /phase0/xtce-command.xtce
COPY phase0/xtce-calibration.rb /phase0/xtce-calibration.rb
COPY phase0/xtce-calibration.xtce /phase0/xtce-calibration.xtce
COPY phase0/xtce-array.rb /phase0/xtce-array.rb
COPY phase0/xtce-array.xtce /phase0/xtce-array.xtce
COPY phase0/xtce-diagnostics.rb /phase0/xtce-diagnostics.rb
COPY phase0/xtce-command-array.rb /phase0/xtce-command-array.rb
COPY phase0/xtce-command-array.xtce /phase0/xtce-command-array.xtce
COPY phase0/xtce-enums.rb /phase0/xtce-enums.rb
COPY phase0/xtce-enums.xtce /phase0/xtce-enums.xtce
COPY phase0/xtce-restrictions.rb /phase0/xtce-restrictions.rb
COPY phase0/xtce-restrictions.xtce /phase0/xtce-restrictions.xtce
COPY phase0/xtce-strings.rb /phase0/xtce-strings.rb
COPY phase0/xtce-strings.xtce /phase0/xtce-strings.xtce
COPY phase0/xtce-offsets.rb /phase0/xtce-offsets.rb
COPY phase0/xtce-offsets.xtce /phase0/xtce-offsets.xtce
COPY phase0/xtce-byte-order.rb /phase0/xtce-byte-order.rb
COPY phase0/xtce-byte-order.xtce /phase0/xtce-byte-order.xtce
COPY phase0/conversions.txt /phase0/conversions.txt
COPY phase0/limits-processors.txt /phase0/limits-processors.txt
COPY phase0/limits-responses.txt /phase0/limits-responses.txt
COPY phase0/limits-groups.txt /phase0/limits-groups.txt

WORKDIR /phase0

CMD ["ruby", "/phase0/generate-baseline.rb"]
