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
COPY phase0/limits-group-files.rb /phase0/limits-group-files.rb
COPY phase0/xtce-basic.rb /phase0/xtce-basic.rb
COPY phase0/xtce-basic.xtce /phase0/xtce-basic.xtce
COPY phase0/conversions.txt /phase0/conversions.txt
COPY phase0/limits-processors.txt /phase0/limits-processors.txt
COPY phase0/limits-responses.txt /phase0/limits-responses.txt
COPY phase0/limits-groups.txt /phase0/limits-groups.txt

WORKDIR /phase0

CMD ["ruby", "/phase0/generate-baseline.rb"]
