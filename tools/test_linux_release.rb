require "minitest/autorun"
require "open3"
require "tmpdir"
require "fileutils"
require "yaml"

class LinuxReleaseTest < Minitest::Test
  WORKFLOW = File.expand_path("../.github/workflows/Release for Linux.yml", __dir__)
  SHA = "0123456789abcdef0123456789abcdef01234567"

  def setup
    @dir = Dir.mktmpdir("linux-release-test")
    FileUtils.mkdir_p("#{@dir}/bin")
    FileUtils.mkdir_p("#{@dir}/release")
    File.write("#{@dir}/release/package", "package")
    File.write("#{@dir}/notes.md", "notes")
    File.write("#{@dir}/bin/gh", <<~'MOCK')
      #!/usr/bin/env ruby
      dir = ENV.fetch("TEST_STATE")
      File.open("#{dir}/calls", "a") { |f| f.puts ARGV.join(" ") }
      if ARGV[0, 2] == ["release", "create"]
        abort "wrong tag" unless File.read("#{dir}/ref") == ENV.fetch("SHA")
        abort "old release not deleted" if File.exist?("#{dir}/release-id")
        File.write("#{dir}/created", "yes")
        exit
      end
      method_index = ARGV.index("--method")
      method = method_index ? ARGV.fetch(method_index + 1) : "GET"
      endpoint = ARGV.find { |arg| arg.start_with?("repos/") }
      fail_api = ->(code) { warn "gh: error (HTTP #{code})"; exit 1 }
      case "#{method} #{endpoint}"
      when %r{^GET repos/.*/git/ref/tags/}
        fail_api.call(500) if File.exist?("#{dir}/fail-ref")
        File.exist?("#{dir}/ref") ? (puts "{}") : fail_api.call(404)
      when %r{^POST repos/.*/git/refs$}
        if File.exist?("#{dir}/race")
          File.write("#{dir}/ref", "other-commit")
          fail_api.call(422)
        end
        File.write("#{dir}/ref", ENV.fetch("SHA"))
      when %r{^PATCH repos/.*/git/refs/tags/}
        abort "not forced" unless ARGV.include?("force=true")
        File.write("#{dir}/ref", ENV.fetch("SHA"))
      when %r{^GET repos/.*/releases/tags/}
        fail_api.call(403) if File.exist?("#{dir}/fail-release")
        File.exist?("#{dir}/release-id") ? (puts "42") : fail_api.call(404)
      when %r{^DELETE repos/.*/releases/42$}
        fail_api.call(403) if File.exist?("#{dir}/fail-delete")
        File.delete("#{dir}/release-id")
      else
        abort "unexpected call: #{ARGV.inspect}"
      end
    MOCK
    FileUtils.chmod(0o755, "#{@dir}/bin/gh")
    File.write("#{@dir}/bin/git", "#!/bin/sh\nprintf '%s\\n' \"$SHA\"\n")
    FileUtils.chmod(0o755, "#{@dir}/bin/git")
    @env = {
      "PATH" => "#{@dir}/bin:#{ENV.fetch("PATH")}",
      "TEST_STATE" => @dir,
      "GITHUB_REPOSITORY" => "owner/repo",
      "GITHUB_SERVER_URL" => "https://github.com",
      "GITHUB_STEP_SUMMARY" => "#{@dir}/summary",
      "RUNNER_TEMP" => @dir,
      "GH_TOKEN" => "dummy",
      "SHA" => SHA,
      "TAG" => "v1.2.3",
      "VERSION" => "1.2.3",
      "PRERELEASE" => "false"
    }
    workflow = YAML.load_file(WORKFLOW, aliases: true)
    @prepare_script = workflow.fetch("jobs").fetch("prepare").fetch("steps")
      .find { |step| step["id"] == "check" }.fetch("run")
    @script = workflow.fetch("jobs").fetch("publish").fetch("steps")
      .find { |step| step["name"] == "Replace the tag and the Release" }.fetch("run")
  end

  def teardown
    FileUtils.remove_entry(@dir)
  end

  def run_publish
    Open3.capture3(@env, "bash", "--noprofile", "--norc", "-eo", "pipefail",
                   stdin_data: @script, chdir: @dir)
  end

  def test_prepare_accepts_existing_tag_and_release
    File.write("#{@dir}/ref", "old-commit")
    File.write("#{@dir}/release-id", "42")
    env = @env.merge(
      "REQUESTED_VERSION" => "1.2.3",
      "GOOGLE_CLIENT_ID_SOURCE" => "repository-variable",
      "GOOGLE_CLIENT_ID_INPUT" => "",
      "GOOGLE_CLIENT_ID_VARIABLE" => "google-id",
      "ONEDRIVE_CLIENT_ID_SOURCE" => "repository-variable",
      "ONEDRIVE_CLIENT_ID_INPUT" => "",
      "ONEDRIVE_CLIENT_ID_VARIABLE" => "onedrive-id",
      "GITHUB_OUTPUT" => "#{@dir}/output"
    )
    _, err, status = Open3.capture3(env, "bash", "--noprofile", "--norc", "-eo", "pipefail",
                                    stdin_data: @prepare_script, chdir: @dir)
    assert status.success?, err
    assert_includes File.read("#{@dir}/output"), "tag=v1.2.3\n"
    refute File.exist?("#{@dir}/calls")
  end

  def test_creates_tag_and_release_when_absent
    _, err, status = run_publish
    assert status.success?, err
    assert_equal SHA, File.read("#{@dir}/ref")
    assert File.exist?("#{@dir}/created")
    assert_includes File.read("#{@dir}/calls"), "--verify-tag"
  end

  def test_replaces_existing_tag_and_release
    File.write("#{@dir}/ref", "old-commit")
    File.write("#{@dir}/release-id", "42")
    _, err, status = run_publish
    assert status.success?, err
    assert_equal SHA, File.read("#{@dir}/ref")
    assert File.exist?("#{@dir}/created")
    refute File.exist?("#{@dir}/release-id")
    calls = File.readlines("#{@dir}/calls")
    update = calls.index { |line| line.include?("--method PATCH") }
    deletion = calls.index { |line| line.include?("--method DELETE") }
    creation = calls.index { |line| line.start_with?("release create ") }
    assert_operator update, :<, deletion
    assert_operator deletion, :<, creation
    assert_includes calls.fetch(update), "sha=#{SHA} -F force=true"
  end

  def test_replaces_existing_tag_without_a_release
    File.write("#{@dir}/ref", "old-commit")
    _, err, status = run_publish
    assert status.success?, err
    assert_equal SHA, File.read("#{@dir}/ref")
    assert File.exist?("#{@dir}/created")
  end

  def test_replaces_existing_release_without_a_tag
    File.write("#{@dir}/release-id", "42")
    _, err, status = run_publish
    assert status.success?, err
    assert_equal SHA, File.read("#{@dir}/ref")
    assert File.exist?("#{@dir}/created")
    refute File.exist?("#{@dir}/release-id")
  end

  def test_replaces_tag_created_during_creation
    File.write("#{@dir}/race", "yes")
    _, err, status = run_publish
    assert status.success?, err
    assert_equal SHA, File.read("#{@dir}/ref")
    assert_includes File.read("#{@dir}/calls"), "--method PATCH"
  end

  def test_api_errors_do_not_create_release
    File.write("#{@dir}/fail-ref", "yes")
    _, err, status = run_publish
    refute status.success?
    assert_includes err, "HTTP 500"
    refute File.exist?("#{@dir}/created")
  end

  def test_failed_release_deletion_does_not_create_release
    File.write("#{@dir}/ref", "old-commit")
    File.write("#{@dir}/release-id", "42")
    File.write("#{@dir}/fail-delete", "yes")
    _, err, status = run_publish
    refute status.success?
    assert_includes err, "HTTP 403"
    assert File.exist?("#{@dir}/release-id")
    refute File.exist?("#{@dir}/created")
  end

  def test_release_lookup_failure_does_not_create_release
    File.write("#{@dir}/fail-release", "yes")
    _, err, status = run_publish
    refute status.success?
    assert_includes err, "HTTP 403"
    refute File.exist?("#{@dir}/created")
  end

  def test_prerelease_is_not_marked_latest
    @env["PRERELEASE"] = "true"
    _, err, status = run_publish
    assert status.success?, err
    calls = File.read("#{@dir}/calls")
    assert_includes calls, "--prerelease"
    assert_includes calls, "--latest=false"
  end
end
