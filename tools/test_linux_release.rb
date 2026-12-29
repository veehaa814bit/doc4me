require "minitest/autorun"
require "open3"
require "tmpdir"
require "fileutils"
require "yaml"

class PlatformReleaseTest < Minitest::Test
  WORKFLOW_NAME = ENV.fetch("DOC4ME_RELEASE_WORKFLOW", "Release for Linux.yml")
  WORKFLOW = File.expand_path("../.github/workflows/#{WORKFLOW_NAME}", __dir__)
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
      "PRERELEASE" => "false",
      "LINUX" => "true",
      "WINDOWS" => "true",
      "WINDOWS_X86" => "true",
      "WINDOWS_X64" => "true"
    }
    @workflow = YAML.load_file(WORKFLOW, aliases: true)
    @prepare_script = @workflow.fetch("jobs").fetch("prepare").fetch("steps")
      .find { |step| step["id"] == "check" }.fetch("run")
    @script = @workflow.fetch("jobs").fetch("publish").fetch("steps")
      .find { |step| step["name"] == "Replace the tag and the Release" }.fetch("run")
    @collect_script = @workflow.fetch("jobs").fetch("publish").fetch("steps")
      .find { |step| step["name"] == "Collect the release files" }.fetch("run")
    @notes_script = @workflow.fetch("jobs").fetch("publish").fetch("steps")
      .find { |step| step["name"] == "Write the release notes" }.fetch("run")
    @combined = WORKFLOW_NAME == "release windows and Linux.yml"
    @targets = if @combined
      %w[windows-x86 windows-x64 linux-x86_64]
    elsif WORKFLOW_NAME == "Release for Linux.yml"
      ["linux-x86_64"]
    else
      ["windows-x64"]
    end
    @target = @targets.first
  end

  def teardown
    FileUtils.remove_entry(@dir)
  end

  def run_publish
    Open3.capture3(@env, "bash", "--noprofile", "--norc", "-eo", "pipefail",
                   stdin_data: @script, chdir: @dir)
  end

  def run_collect
    FileUtils.rm_f("#{@dir}/release/package")
    Open3.capture3(@env, "bash", "--noprofile", "--norc", "-eo", "pipefail",
                   stdin_data: @collect_script, chdir: @dir)
  end

  def create_artifact(commit: SHA, version: "1.2.3")
    @targets.each do |target|
      dir = "#{@dir}/artifacts/doc4me-#{target}-#{SHA}"
      FileUtils.mkdir_p(dir)
      File.write("#{dir}/SOURCE_COMMIT.txt", "#{commit}\n")
      File.write("#{dir}/VERSION.txt", "#{version}\n")
      File.write("#{dir}/#{@combined ? "package-#{target}" : "package"}", "package")
      File.write("#{dir}/BINARY_INFO.txt", "build info")
      if target.start_with?("windows-")
        arch = target.delete_prefix("windows-")
        File.write("#{dir}/doc4me-#{version}-windows-#{arch}.msi", "installer")
        File.write("#{dir}/doc4me-#{version}-windows-#{arch}-portable.zip", "portable")
      end
    end
  end

  def test_platform_build_is_wired_to_release
    if @combined
      expected = {
        "windows-x86" => "./.github/workflows/build-windows-x86.yml",
        "windows-x64" => "./.github/workflows/build-windows-x64.yml",
        "linux" => "./.github/workflows/build-linux.yml"
      }
      expected.each do |job, workflow|
        build = @workflow.fetch("jobs").fetch(job)
        assert_equal workflow, build.fetch("uses")
        assert_includes @workflow.fetch("jobs").fetch("publish").fetch("needs"), job
        assert_equal "${{ needs.prepare.outputs.sha }}", build.fetch("with").fetch("ref")
        assert_equal "${{ needs.prepare.outputs.version }}", build.fetch("with").fetch("version")
        refute build.fetch("with").key?("google-client-id")
        refute build.fetch("with").key?("onedrive-client-id")
        refute build.key?("secrets")
      end
      refute_includes File.read(WORKFLOW), "repository-variable"
      return
    end

    job = @target == "windows-x64" ? "windows" : "linux"
    build = @workflow.fetch("jobs").fetch(job)
    assert_equal "./.github/workflows/build-#{job == "windows" ? "windows-x64" : "linux"}.yml", build.fetch("uses")
    assert_includes @workflow.fetch("jobs").fetch("publish").fetch("needs"), job
    assert_equal "${{ needs.prepare.outputs.sha }}", build.fetch("with").fetch("ref")
    assert_equal "${{ needs.prepare.outputs.version }}", build.fetch("with").fetch("version")
    assert_equal "${{ needs.prepare.outputs.google-client-id }}", build.fetch("with").fetch("google-client-id")
    assert_equal "${{ needs.prepare.outputs.onedrive-client-id }}", build.fetch("with").fetch("onedrive-client-id")
  end

  def test_collects_matching_artifact_and_checksums
    create_artifact
    _, err, status = run_collect
    assert status.success?, err
    @targets.each do |target|
      package = @combined ? "package-#{target}" : "package"
      assert_equal "package", File.read("#{@dir}/release/#{package}")
    end
    @targets.each do |target|
      assert_equal "build info", File.read("#{@dir}/release/BINARY_INFO-#{target}.txt")
    end
    _, checksum_err, checksum_status = Open3.capture3(
      "sha256sum", "--check", "SHA256SUMS.txt", chdir: "#{@dir}/release"
    )
    assert checksum_status.success?, checksum_err
  end

  def test_missing_artifact_blocks_collection
    @targets.each do |target|
      create_artifact
      FileUtils.rm_rf("#{@dir}/artifacts/doc4me-#{target}-#{SHA}")
      _, err, status = run_collect
      refute status.success?, "#{target}: #{err}"
    end
  end

  def test_mismatched_commit_blocks_collection
    create_artifact(commit: "wrong-commit")
    _, err, status = run_collect
    refute status.success?, err
    refute File.exist?("#{@dir}/release/package")
  end

  def test_mismatched_version_blocks_collection
    create_artifact(version: "1.2.4")
    _, err, status = run_collect
    refute status.success?, err
    refute File.exist?("#{@dir}/release/package")
  end

  if WORKFLOW_NAME == "release for windows x64.yml" || WORKFLOW_NAME == "release windows and Linux.yml"
    def test_windows_and_linux_share_version_concurrency
      linux = YAML.load_file(File.expand_path("../.github/workflows/Release for Linux.yml", __dir__), aliases: true)
      assert_equal linux.fetch("concurrency").fetch("group"), @workflow.fetch("concurrency").fetch("group")
      return unless @combined

      windows = YAML.load_file(File.expand_path("../.github/workflows/release for windows x64.yml", __dir__), aliases: true)
      assert_equal windows.fetch("concurrency").fetch("group"), @workflow.fetch("concurrency").fetch("group")
    end

    def test_collects_prerelease_windows_packages
      @env["VERSION"] = "1.2.3-rc.1"
      create_artifact(version: @env.fetch("VERSION"))
      _, err, status = run_collect
      assert status.success?, err
      (@combined ? %w[x86 x64] : %w[x64]).each do |arch|
        assert File.exist?("#{@dir}/release/doc4me-1.2.3-rc.1-windows-#{arch}.msi")
        assert File.exist?("#{@dir}/release/doc4me-1.2.3-rc.1-windows-#{arch}-portable.zip")
      end
    end

    def test_missing_or_empty_windows_package_blocks_collection
      (@combined ? %w[x86 x64] : %w[x64]).each do |arch|
        target = "windows-#{arch}"
        ["doc4me-1.2.3-windows-#{arch}.msi", "doc4me-1.2.3-windows-#{arch}-portable.zip"].each do |name|
          create_artifact
          path = "#{@dir}/artifacts/doc4me-#{target}-#{SHA}/#{name}"
          FileUtils.rm_f(path)
          _, _, missing = run_collect
          refute missing.success?, "#{name} must be present"
          File.write(path, "")
          _, _, empty = run_collect
          refute empty.success?, "#{name} must not be empty"
        end
      end
    end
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
    assert_includes File.read("#{@dir}/calls"), "--notes-file #{@dir}/notes.md"
  end

  def test_missing_release_notes_do_not_block_publish
    FileUtils.rm_f("#{@dir}/notes.md")
    FileUtils.mkdir_p("#{@dir}/workflow/tools")
    FileUtils.cp(File.join(__dir__, "release_notes.py"), "#{@dir}/workflow/tools/release_notes.py")
    File.write("#{@dir}/workflow/tools/test_release_notes.py", "")
    File.write("#{@dir}/bin/ruby", "#!/bin/sh\nexit 0\n")
    FileUtils.chmod(0o755, "#{@dir}/bin/ruby")
    out, err, status = Open3.capture3(@env, "bash", "--noprofile", "--norc", "-eo", "pipefail",
                                      stdin_data: @notes_script, chdir: @dir)
    assert status.success?, err
    assert_includes out, "No release notes found"
    refute File.exist?("#{@dir}/notes.md")
    FileUtils.rm_f("#{@dir}/bin/ruby")
    _, err, status = run_publish
    assert status.success?, err
    assert File.exist?("#{@dir}/created")
    calls = File.read("#{@dir}/calls")
    assert_includes calls, "--notes "
    refute_includes calls, "--notes-file"
  end

  def test_generic_release_workflow_skips_missing_notes_and_publishes
    workflow = YAML.load_file(File.expand_path("../.github/workflows/release_yml", __dir__), aliases: true)
    steps = workflow.fetch("jobs").fetch("publish").fetch("steps")
    notes_script = steps.find { |step| step["name"] == "Write the release notes" }.fetch("run")
    publish_script = steps.find { |step| step["name"] == "Create the tag and the Release" }.fetch("run")

    FileUtils.rm_f("#{@dir}/notes.md")
    FileUtils.mkdir_p("#{@dir}/workflow/tools")
    FileUtils.cp(File.join(__dir__, "release_notes.py"), "#{@dir}/workflow/tools/release_notes.py")
    File.write("#{@dir}/workflow/tools/test_release_notes.py", "")
    out, err, status = Open3.capture3(@env, "bash", "--noprofile", "--norc", "-eo", "pipefail",
                                      stdin_data: notes_script, chdir: @dir)
    assert status.success?, err
    assert_includes out, "No release notes found"
    refute File.exist?("#{@dir}/notes.md")

    File.write("#{@dir}/bin/gh", <<~'MOCK')
      #!/usr/bin/env ruby
      dir = ENV.fetch("TEST_STATE")
      File.open("#{dir}/calls", "a") { |file| file.puts ARGV.join(" ") }
      if ARGV[0, 2] == ["release", "create"]
        notes_index = ARGV.index("--notes")
        abort "missing empty release notes" unless notes_index && ARGV[notes_index + 1] == ""
        File.write("#{dir}/created", "yes")
        exit
      end
      warn "gh: error (HTTP 404)"
      exit 1
    MOCK
    FileUtils.chmod(0o755, "#{@dir}/bin/gh")
    out, err, status = Open3.capture3(@env, "bash", "--noprofile", "--norc", "-eo", "pipefail",
                                     stdin_data: publish_script, chdir: @dir)
    assert status.success?, "#{out}\n#{err}"
    assert File.exist?("#{@dir}/created")
    calls = File.read("#{@dir}/calls")
    assert_includes calls, "--notes "
    refute_includes calls, "--notes-file"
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
