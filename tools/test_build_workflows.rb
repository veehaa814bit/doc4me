require "minitest/autorun"
require "open3"
require "tmpdir"
require "fileutils"
require "yaml"

class BuildWorkflowsTest < Minitest::Test
  ROOT = File.expand_path("..", __dir__)
  BUILDS = %w[linux macos web windows-arm64 windows-x64 windows-x86].freeze
  DESKTOP = %w[linux macos windows-arm64 windows-x64 windows-x86].freeze
  SHA = "0123456789abcdef0123456789abcdef01234567"

  def workflow(name)
    YAML.load_file(File.join(ROOT, ".github/workflows/build-#{name}.yml"))
  end

  def test_artifact_builds_are_callable_regardless_of_caller_event
    BUILDS.each do |name|
      definition = workflow(name)
      assert definition.fetch(true).key?("workflow_dispatch"), name
      assert definition.fetch(true).key?("workflow_call"), name
      refute definition.fetch("jobs").fetch("build").key?("if"), name
    end
  end

  def test_reusable_builds_can_disable_the_cache
    (BUILDS + ["web-pages"]).each do |name|
      definition = workflow(name)
      option = definition.fetch(true).fetch("workflow_call").fetch("inputs").fetch("disable-cache")
      assert_equal "boolean", option.fetch("type"), name
      assert_equal false, option.fetch("default"), name
      cache = definition.fetch("jobs").fetch("build").fetch("steps")
        .find { |step| step.fetch("uses", "").start_with?("Swatinem/rust-cache@") }
      assert_equal "${{ !inputs.disable-cache }}", cache.fetch("if"), name
    end
  end

  def test_pages_deployment_still_requires_explicit_opt_in
    definition = workflow("web-pages")
    option = definition.fetch(true).fetch("workflow_call").fetch("inputs").fetch("deploy-pages")
    assert_equal false, option.fetch("default")
    %w[build deploy].each do |job|
      assert_equal "(github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main') || inputs.deploy-pages",
                   definition.fetch("jobs").fetch(job).fetch("if")
    end
  end

  def test_desktop_builds_accept_and_validate_cloud_configuration
    DESKTOP.each do |name|
      definition = workflow(name)
      call = definition.fetch(true).fetch("workflow_call")
      %w[google-client-id onedrive-client-id].each do |input|
        assert_equal "string", call.fetch("inputs").fetch(input).fetch("type"), name
      end
      assert_equal false, call.fetch("secrets").fetch("google_client_secret").fetch("required"), name
      source = definition.fetch("jobs").fetch("build").fetch("steps").find { |step| step["id"] == "source" }
      assert_equal "${{ inputs.google-client-id }}", source.fetch("env").fetch("GOOGLE_CLIENT_ID"), name
      assert_equal "${{ inputs.onedrive-client-id }}", source.fetch("env").fetch("ONEDRIVE_CLIENT_ID"), name
      assert_includes source.fetch("env").fetch("GOOGLE_CLIENT_SECRET"), "secrets.google_client_secret", name

      Dir.mktmpdir("build-workflow-test") do |dir|
        FileUtils.mkdir_p("#{dir}/bin")
        File.write("#{dir}/bin/git", "#!/bin/sh\nprintf '%s\\n' '#{SHA}'\n")
        FileUtils.chmod(0o755, "#{dir}/bin/git")
        env = {
          "PATH" => "#{dir}/bin:#{ENV.fetch("PATH")}",
          "GITHUB_OUTPUT" => "#{dir}/output",
          "GITHUB_ENV" => "#{dir}/env",
          "GITHUB_STEP_SUMMARY" => "#{dir}/summary",
          "REQUESTED_VERSION" => "1.2.3",
          "FILE_NAME" => "commit",
          "ABOUT" => "commit",
          "GOOGLE_CLIENT_ID" => "google-id",
          "ONEDRIVE_CLIENT_ID" => "onedrive-id",
          "GOOGLE_CLIENT_SECRET" => "client-secret"
        }
        _, stderr, status = Open3.capture3(env, "bash", "-eo", "pipefail", stdin_data: source.fetch("run"), chdir: dir)
        assert status.success?, "#{name}: #{stderr}"
        result = File.read("#{dir}/env")
        assert_includes result, "DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_ID=google-id\n", name
        assert_includes result, "DOC4ME_DESKTOP_ONEDRIVE_CLIENT_ID=onedrive-id\n", name
        assert_includes result, "DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_SECRET=client-secret\n", name
        assert_equal "#{SHA}\n", File.read("#{dir}/dist/release/SOURCE_COMMIT.txt"), name

        %w[GOOGLE_CLIENT_ID ONEDRIVE_CLIENT_ID GOOGLE_CLIENT_SECRET].each do |key|
          FileUtils.rm_f("#{dir}/env")
          _, _, invalid = Open3.capture3(env.merge(key => "bad\nvalue"), "bash", "-eo", "pipefail",
                                        stdin_data: source.fetch("run"), chdir: dir)
          refute invalid.success?, "#{name}: #{key} accepted a newline"
          refute File.exist?("#{dir}/env"), "#{name}: #{key} was written before validation"
        end
      end
    end
  end
end
