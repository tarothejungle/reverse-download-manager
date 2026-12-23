$ErrorActionPreference = 'Stop'

# This script is launched inside the offline Sandbox from its read-only input.
$result = 'C:\RDM-QA\results\video-job-tests.txt'
$stage = 'C:\RDM-QA\results\video-job-stage.txt'
try {
    'script-started' | Set-Content -Path $stage -Encoding UTF8
    $run = Join-Path $env:TEMP ('rdlm-video-job-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $run | Out-Null
    $env:RDM_JOB_FIXTURE_EXE = 'C:\RDM-QA\input\video-job-fixture.exe'
    $env:RDM_PROBE_FIXTURE_EXE = 'C:\RDM-QA\input\video-probe-fixture.exe'
    $env:RDM_TRANSFER_FIXTURE_EXE = 'C:\RDM-QA\input\video-transfer-fixture.exe'
    'test-starting' | Set-Content -Path $stage -Encoding UTF8
    $testOutput = @()
    $exit = 0
    $tests = @(
        'video_job_windows::tests::attribute_list_can_reference_an_owned_empty_job',
        'video_job_windows::tests::encoded_arguments_round_trip_through_fixture',
        'video_job_windows::tests::explicit_environment_does_not_inherit_parent_variables',
        'video_job_windows::tests::failed_validation_closes_process_admission',
        'video_job_windows::tests::isolated_launcher_assigns_leader_and_descendants_before_execution',
        'video_job_windows::tests::managed_job_cancellation_stops_descendant_and_disallows_publication',
        'video_job_windows::tests::concurrent_start_and_cancel_never_leaves_a_live_job',
        'video_job_windows::tests::managed_job_success_requires_publication',
        'video_job_windows::tests::managed_job_captures_stdout_with_closed_stdin',
        'video_job_windows::tests::captured_job_contains_and_terminates_descendant',
        'video_job_windows::tests::uncertain_tracking_never_authorizes_publication',
        'video_job_windows::tests::unobserved_descendant_does_not_authorize_publication',
        'video_job_windows::tests::observed_successful_descendant_allows_publication_after_signal',
        'video_job_windows::tests::multiple_generations_are_observed_and_cancelled_before_completion',
        'video_job_windows::tests::fixture_leader_exits_before_descendants_and_termination_waits_for_empty_job',
        'video_job_windows::tests::new_job_is_empty_noninheritable_and_prevents_breakaway',
        'video_probe::tests::subprocess_probe_handles_output_failure_size_and_timeout',
        'video_probe::tests::managed_probe_handles_output_failure_size_and_timeout',
        'video_probe::tests::managed_probe_timeout_stops_descendant',
        'video_probe::tests::owned_probe_cleans_only_its_private_directory',
        'video_probe::tests::dropping_managed_probe_requests_descendant_termination',
        'video_transfer::tests::failed_fixture_produces_only_partial_stage_and_never_publishes',
        'video_transfer::tests::failed_process_with_final_looking_file_is_not_accepted',
        'video_transfer::tests::fixture_pipeline_keeps_existing_destination_until_user_selects_new_name',
        'video_transfer::tests::managed_pipeline_publishes_only_after_group_quiescence',
        'video_transfer::tests::managed_transfer_cancel_after_quiescence_does_not_publish',
        'video_transfer::tests::managed_pipeline_rejects_failed_process_with_final_looking_output',
        'video_transfer::tests::prepared_command_reaches_isolated_fixture_and_stages_expected_bytes'
    )
    foreach ($test in $tests) {
        $fixtureDir = Join-Path $run ([guid]::NewGuid().ToString('N'))
        New-Item -ItemType Directory -Path $fixtureDir | Out-Null
        $env:RDM_JOB_FIXTURE_DIR = $fixtureDir
        $testOutput += "Test: $test"
        $output = @(& 'C:\RDM-QA\input\rdlm-core-tests.exe' --ignored --exact $test --test-threads=1 2>&1)
        $testOutput += $output
        if ($LASTEXITCODE -ne 0) { $exit = 1 }
        if (-not ($output -contains "test $test ... ok")) {
            $testOutput += "Expected test did not pass: $test"
            $exit = 1
        }
    }
    'test-finished' | Set-Content -Path $stage -Encoding UTF8
    $testOutput += "Test exit code: $exit"
    $temporaryResult = "$result.tmp"
    $testOutput | Set-Content -Path $temporaryResult -Encoding UTF8
    Move-Item -LiteralPath $temporaryResult -Destination $result
    exit $exit
} catch {
    $_ | Out-String | Set-Content -Path $result -Encoding UTF8
    exit 1
}
