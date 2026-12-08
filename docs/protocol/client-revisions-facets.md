# Protocol facet evolution (union of key binaries)


## endpoints

**8.5.0.686 baseline (93)**: api/app_help, api/at_install_time_addhost, api/at_install_time_checkauth, api/at_install_time_checkhguid, api/at_install_time_checkuser, api/at_install_time_create_account_and_addhost, api/clientversion.xml, api/create_account_in_group_and_add_backup_client, api/domainlicensezipdownload, api/filecheck, api/finish_b1_client_log_upload, api/get_bz_comb_for_date_from_central_authority, api/get_bzff_backup_file_from_pod, api/get_fguids, api/get_file_from_vault, api/get_hguids, api/get_userpriv_from_central_authority, api/gethguidstatszip, api/host_testimony, api/hostkey, api/inherit_backup_state_client_unfreeze, api/inherit_backup_state_download_commit, api/inherit_backup_state_download_one_bzdone, api/inherit_backup_state_download_request, api/inherit_backup_state_info, api/restoreinfo, api/restorezipdownloadex, api/speed_test_to_vault, api/start_b1_client_log_upload, api/sync_host_info, api/ul, api/upload_backup_state_extras, api/upload_batch_of_files, api/upload_bzcomb, api/upload_healing_log, api/upload_metadata_archive, api/upload_to_vault, api2/get_b1_upload_urls, b2_acc_id, b2_accnt_id, b2_acct_authorization_token, b2_acct_id, b2_app_key, b2_application_key, b2_authorize_account, b2_base_api_url, b2_c_backblaze_agent, b2_copy_folder_and_prep_for_upload, b2_create_bucket, b2_create_session_with_credentials, b2_delete_file_by_id, b2_delete_files_in_fastflat_list, b2_dst_folder_name, b2_get_fastflat_of_all_files, b2_get_fastflat_of_current_files, b2_get_file_info, b2_get_upload_url, b2_get_verbose_fastflat_of_all_files, b2_get_verbose_fastflat_of_current_files, b2_hex_acc_id, b2_hex_account_id, b2_hex_acct_id, b2_hide_file, b2_list_buckets, b2_preptest, b2_purge_all_files, b2_purge_hidden_files, b2_sort_fastflat_by_event_time, b2_split, b2_split_file, b2_sync, b2_thread, b2_top_level_test_file, b2_unsplit_file, b2_upload_auth_token, b2_upload_file, b2_upload_file_hex, b2_upload_file_url, b2_upload_folder, b2_upload_url, b2api/v1/b2_authorize_account, b2api/v1/b2_create_bucket, b2api/v1/b2_create_session, b2api/v1/b2_create_session_with_credentials, b2api/v1/b2_delete_file_version, b2api/v1/b2_download_file_by_id, b2api/v1/b2_get_file_info, b2api/v1/b2_get_upload_url, b2api/v1/b2_hide_file, b2api/v1/b2_list_buckets, b2api/v1/b2_list_file_names, b2api/v1/b2_list_file_versions, b2api/v1/b2_present_credentials

- **9.0.1.768 → 9.0.1.778**
  - `+` `api/b1`, `api/b2`, `api/base`, `api/download_b1_files_from_vault`, `api2/list_b1_computers`, `api2/user_b1_build_file_tree`, `b2_present_credentials`, `b2api/v1/b2_close_session`, `b2api/v2/b2_authorize_account`
- **9.0.2.784 → 9.0.2.790**
  - `-` `api/get_bz_comb_for_date_from_central_authority`, `api/get_bzff_backup_file_from_pod`, `api/get_file_from_vault`, `api/get_userpriv_from_central_authority`, `b2_acc_id`, `b2_accnt_id`, `b2_acct_authorization_token`, `b2_acct_id`, `b2_app_key`, `b2_application_key`, `b2_authorize_account`, `b2_base_api_url`, `b2_c_backblaze_agent`, `b2_copy_folder_and_prep_for_upload`, `b2_create_bucket`, `b2_delete_file_by_id`, `b2_delete_files_in_fastflat_list`, `b2_dst_folder_name`, `b2_get_fastflat_of_all_files`, `b2_get_fastflat_of_current_files`, `b2_get_file_info`, `b2_get_upload_url`, `b2_get_verbose_fastflat_of_all_files`, `b2_get_verbose_fastflat_of_current_files`, `b2_hex_acc_id`, `b2_hex_account_id`, `b2_hex_acct_id`, `b2_hide_file`, `b2_list_buckets`, `b2_preptest`, `b2_purge_all_files`, `b2_purge_hidden_files`, `b2_sort_fastflat_by_event_time`, `b2_split`, `b2_split_file`, `b2_sync`, `b2_thread`, `b2_top_level_test_file`, `b2_unsplit_file`, `b2_upload_auth_token`, `b2_upload_file`, `b2_upload_file_hex`, `b2_upload_file_url`, `b2_upload_folder`, `b2_upload_url`, `b2api/v1/b2_authorize_account`, `b2api/v1/b2_create_bucket`, `b2api/v1/b2_create_session_with_credentials`, `b2api/v1/b2_delete_file_version`, `b2api/v1/b2_download_file_by_id`, `b2api/v1/b2_get_file_info`, `b2api/v1/b2_get_upload_url`, `b2api/v1/b2_hide_file`, `b2api/v1/b2_list_buckets`, `b2api/v1/b2_list_file_names`, `b2api/v1/b2_list_file_versions`
- **9.0.2.806 → 9.1.0.818**
  - `+` `api2/at_install_time_add_host`, `api2/get_server_time`
  - `-` `api/at_install_time_addhost`, `api/at_install_time_checkauth`, `api/at_install_time_checkhguid`, `api/at_install_time_checkuser`
- **9.1.0.818 → 9.1.0.832**
  - `-` `api/at_install_time_create_account_and_addhost`
- **9.2.1.860 → 9.2.2.878**
  - `+` `api2/upload_healing_report`, `api2/upload_restore_stats`
- **9.2.2.898 → 10.0.0.1030**
  - `+` `api/inherit_backup_state_info_secure`, `api/set_pek`, `api/set_pek_group`
  - `-` `api/hostkey`, `api/ul`
- **10.0.0.1030 → 10.0.1.1038**
  - `+` `api/cluster_restore`, `api/hostkey`, `api/myrestore_download`, `api/ul_backup_state_extras`, `api/upload_batch_of_files_to_server_chosen_vault`, `api2/user_b1_shared_files`, `api2/version_history_estimate_for_computer`, `api2/version_history_estimate_option_for_unused_license`
- **10.0.1.1038 → 10.0.2.1048**
  - `+` `api/bz_comb_inventory`

## hosts

**8.5.0.686 baseline (44)**: %B2_HOST%, %DEST_HOST%, -00.backblaze.com, api.backblazeb2.com, api.backblazeb2.com/b2api/v1/b2_authorize_account, api.backblazeb2.com/b2api/v1/b2_create_session_with_credentials, api000.backblazeb2.com, api001.backblazeb2.com, bogus-zzz.backblaze.com, ca000.backblaze.com, ca000.backblaze.com/, ca000.backblaze.com/api/clientversion.xml, ca001.backblaze.com, ca001.backblaze.com/, ca001.backblaze.com/api/clientversion.xml, ca002.backblaze.com, ca002.backblaze.com/, ca002.backblaze.com/api/clientversion.xml, ca003.backblaze.com/, ca004.backblaze.com/, ca005.backblaze.com/, ca006.backblaze.com/, ca007.backblaze.com/, ca008.backblaze.com/, f000.backblazeb2.com/file/b2-computer-backup-public, f000.backblazeb2.com/file/b2-computer-backup-public/, help.backblaze.com/, help.backblaze.com/hc/en-us/articles/217665048, help.backblaze.com/hc/en-us/articles/360016436774, help.backblaze.com/hc/en-us/articles/360036929433, help.backblaze.com/hc/en-us/categories/202640058-Backblaze-Personal-Backup, pod-000-0681-00.backblaze.com, secure.backblaze.com, secure.backblaze.com/bzapp_web_assets/public/css/main.css, secure.backblaze.com/bzapp_web_assets/public/pics/backblaze-logo.gif, secure.backblaze.com/bzapp_web_assets/public/pics/checkmark-blue.jpg, secure.backblaze.com/bzapp_web_assets/public/scripts/bootstrap.min.css, ulzzz.backblaze.com, www.backblaze.com, www.backblaze.com/, www.backblaze.com/backing-up-external-hard-drives.html, www.backblaze.com/help.html, www.backblaze.com/mobile.html, www.backblaze.com/remote-backup-everything.html

- **8.5.0.694 → 9.0.0.742**
  - `+` `help.backblaze.com/hc/en-us/articles/15383074527771/`, `help.backblaze.com/hc/en-us/articles/360038171794`, `secure.backblaze.com/mac/install_backblaze.dmg`, `www.backblaze.com/forgot_password.htm`
- **9.0.0.750 → 9.0.1.764**
  - `+` `help.backblaze.com/hc/%LANGUAGE%/articles/20956258257819/`, `www.backblaze.com/cloud-backup/personal`
- **9.0.1.768 → 9.0.1.778**
  - `+` `www.backblaze.com/computer-backup/docs/supported-operating-systems`, `www.backblaze.com/computer-backup/docs/unsupported-operating-systems`, `www.backblaze.com/help`
  - `-` `help.backblaze.com/hc/%LANGUAGE%/articles/20956258257819/`
- **9.0.1.778 → 9.0.2.784**
  - `+` `www.backblaze.com/computer-backup/docs/create-a-restore-client`
- **9.0.2.784 → 9.0.2.790**
  - `-` `api.backblazeb2.com/b2api/v1/b2_authorize_account`, `api.backblazeb2.com/b2api/v1/b2_create_session_with_credentials`, `pod-000-0681-00.backblaze.com`, `secure.backblaze.com/mac/install_backblaze.dmg`
- **9.0.2.806 → 9.1.0.818**
  - `+` `api.backblaze.com`, `www.backblaze.com/computer-backup/docs/resolve-skipped-files`
- **9.1.0.832 → 9.2.0.836**
  - `-` `api001.backblazeb2.com`, `ca001.backblaze.com`
- **9.2.1.860 → 9.2.2.878**
  - `+` `www.backblaze.com/computer-backup/docs/about-backblaze-computer-backup`, `www.backblaze.com/computer-backup/docs/account-security`, `www.backblaze.com/computer-backup/docs/back-up-an-external-hard-drive-mac`, `www.backblaze.com/computer-backup/docs/configure-security-settings-mac`, `www.backblaze.com/computer-backup/docs/install-the-backup-client-mac`, `www.backblaze.com/computer-backup/docs/set-permissions-on-the-backblaze-folder-windows`, `www.backblaze.com/computer-backup/docs/supported-backup-data#exclusions`, `www.backblaze.com/computer-backup/docs/transferring-a-paid-license`, `www.backblaze.com/help/`
  - `-` `help.backblaze.com/`, `help.backblaze.com/hc/en-us/articles/15383074527771/`, `help.backblaze.com/hc/en-us/articles/217665048`, `help.backblaze.com/hc/en-us/articles/360016436774`, `help.backblaze.com/hc/en-us/articles/360036929433`, `help.backblaze.com/hc/en-us/articles/360038171794`, `help.backblaze.com/hc/en-us/categories/202640058-Backblaze-Personal-Backup`
- **10.0.0.1030 → 10.0.1.1038**
  - `+` `help.backblaze.com/hc/en-us/requests/new`
- **10.0.2.1048 → 10.0.3.1076**
  - `+` `www.backblaze.com/computer-backup/docs/resolve-a-safety-freeze`

## formats

**8.5.0.686 baseline (64)**: BzVaultBatchUploadFormat, BzVaultManyUploadFormat, _zxqj_end_sha1_, _zxqk_end_testify_, bz_done, bz_done_, bz_done_chunk, bz_done_consistent, bz_done_file, bz_done_file_name, bz_done_filename, bz_done_files, bz_done_for_chunk, bz_done_for_chunks, bz_done_inconsist, bz_done_internal_consistency, bz_done_itr_i, bz_done_line, bz_done_line_batch_pointer, bz_done_line_is, bz_done_line_too_short, bz_done_line_too_short_k, bz_done_line_version_, bz_done_name, bz_done_sha, bz_done_shrunk_transmission, bz_done_stats, bz_done_too_big, bz_dones, bz_many_files_1, bz_many_files_2, bz_many_files_g, bzcf_bz, bzcf_data, bzcf_diff, bzcf_end, bzcf_header, bzcf_mem, bzcf_sha1, bzcf_shrunk, bzcf_vr1, bzcomb, bzcomb_shrunk, bzdataz.zip, bzend, bzff, bzff32, bzff_backup_file_from_pod, bzff_check_sha1_failed, bzff_chunk_type_zero, bzff_offset_past_end_file, bzff_sanity_failed, bzff_sha1, bzff_sizes_not_equal_len, bzff_test, bzfileids, bzfileids.dat, bzfileids_, bzfileids_bz_done, bzfileids_bzdone_, bzfileids_dat, bzfileids_dat_, bzfileids_dat_cleanup.dat, bzfileids_from_all_bzdone_empty

- **9.0.0.750 → 9.0.1.764**
  - `+` `bz_tofix`, `bz_tofix_`, `bzfileids_dat.txt`, `bzfileids_file`
  - `-` `bzfileids_from_all_bzdone_empty`
- **9.0.1.768 → 9.0.1.778**
  - `+` `bz_done_with_unencrypted`, `bzcomb_sanity_failed`
- **9.0.2.784 → 9.0.2.790**
  - `-` `bz_done_file_name`, `bzff_backup_file_from_pod`
- **9.1.0.832 → 9.2.0.836**
  - `+` `bzfileids.dat_`
- **9.2.2.898 → 10.0.0.1030**
  - `-` `bz_done_name`, `bzff_test`
- **10.0.0.1030 → 10.0.1.1038**
  - `-` `bzfileids_bz_done`, `bzfileids_bzdone_`
- **10.0.1.1038 → 10.0.2.1048**
  - `+` `bzcombs`
  - `-` `bz_done_itr_i`
- **10.0.2.1048 → 10.0.3.1076**
  - `+` `bzcf_missing`
  - `-` `bz_done_stats`

## user_agents

**8.5.0.686 baseline (2)**: User-Agent: %s, backblaze_agent/

- **9.0.2.806 → 9.1.0.818**
  - `+` `BackblazeInstaller`

## auth

**8.5.0.686 baseline (81)**: AccountEmail, AuthToken, Challenge, ChallengeDesc, ChallengeErrorMsg, ChallengeWindow, SMS, SSO, SSO_code_after_trimming, SSO_code_after_url_decoding, SSO_code_after_xml_encoding, SSO_code_full_line, SSO_present_code_from_file, SSortDescriptorCG, SSortDescriptorCSg, Sms, Sso, SsoCompletionHandler, SsoResults, SsoUrl, SsoWatchFile, TOTP, Totp, accountEmail, actualkey, authToken, bzSanity, bz_auth_token, bz_v5, bzauthenticatemethod, bzchk, bzsanity, challenge, challengePassword, challengeType, credentialsType, groupToken, identityType, sSoFar, sSorted, sms, ssOldLogFilesInOneFolder, ssOldLogFilesToSaveCustomerDiskSpace, ssOneLogFile, ssOrRange, sso, ssoFileToWatchOut, ssoUrl, ssoUrlToUse, ssoUrlToUseRet, ssoWatchFile, sso_credentials, sso_credentials_hex, sso_results_filename, sso_text, sso_verify, sso_verify_hex, ssoc, ssocHguid, ssocHguid_in_bzvol_system_volume_folder, ssociate, ssociated, ssociatedDomain, ssociatedHguid, ssociatedHguid_wrong_length, ssociatedHguidsMatch, ssociatedHostWrong, ssociatedName, ssociatedPoints, ssociatedValueTypetSg, ssociatedValueTypetSgz_Xx, ssociatedWith, ssociatedWithHostGUID, ssociatedWithHostGuid, ssociated_hguid, ssociated_hguid_C, ssociated_hguid_in_bzvol_id_file, ssociation, ssor, ssowebserver, totp

- **8.5.0.686 → 8.5.0.694**
  - `+` `ssorCommon`
- **8.5.0.694 → 9.0.0.742**
  - `+` `ChallengeType`, `ssorAction`, `ssorFileLocation`, `ssorID`, `ssorId`, `ssoryViewDisclosed`
- **9.0.1.768 → 9.0.1.778**
  - `+` `ChallengeE`, `SsoWebServer`, `backupCode`, `sMs`, `ssorActionE`, `ssorDownloadFileChunkInfo`, `ssorDownloadFileInfo`, `ssorDownloadFileList`, `ssorDownloadFileListE`, `ssorDownloadFileManager`, `ssorDownloadHunk`, `ssorDownloadHunkManagerE`, `ssorE`, `ssorError`, `ssorLocationGetFromState`, `ssorLocationUpdate`, `ssorMap`, `ssorMapE`, `ssorMapsE`, `ssorRetry`, `ssorSessionInfo`, `ssorSummaryInfo`, `ssorThreadPoolE`, `ssorWorkerThread`, `ssorWorkerThreadE`, `ssorWorkerThreadUserDataE`, `ssorZipArchive`
- **9.0.1.778 → 9.0.2.784**
  - `+` `ssOfClass`, `ssorDownloadHunkE`
- **9.0.2.784 → 9.0.2.790**
  - `-` `SsoWebServer`, `ssOfClass`, `sso_results_filename`
- **9.0.2.790 → 9.0.2.802**
  - `+` `ssOfClass`
- **9.0.2.806 → 9.1.0.818**
  - `+` `CHALLENGE`, `SsoAuthType`, `clientToken`, `ssociatedInformation`, `ssorDownloadHunkEE`, `ssorDownloadHunkENS_`, `ssorDownloadHunkManager`, `ssorDownloadHunkManagerEE`, `ssorDownloadHunkManagerEEE`, `ssorDownloadHunkManagerENS_`, `ssorEE`, `ssorENS_`, `ssorWPtr`
  - `-` `SsoWatchFile`, `ssOfClass`, `ssoWatchFile`, `sso_text`
- **9.1.0.818 → 9.1.0.832**
  - `+` `sso_url`
  - `-` `SsoAuthType`, `ssoFileToWatchOut`
- **9.2.1.852 → 9.2.1.860**
  - `+` `ssOfClass`
- **9.2.1.860 → 9.2.2.878**
  - `+` `SSOThread`, `SsoDidEnd`
  - `-` `sso_verify`, `ssorDownloadFileChunkInfo`, `ssorDownloadFileInfo`, `ssorDownloadFileList`, `ssorSummaryInfo`, `ssorThreadPoolE`
- **9.2.2.898 → 10.0.0.1030**
  - `+` `SsoHelper`, `SsoHttpServerCallBackCompletionHandler`, `SsoRequestHandler`, `grouptoken`, `ssorDownloadHunkEEE`, `ssorEEE`
  - `-` `SsoDidEnd`, `sso_verify_hex`
- **10.0.1.1038 → 10.0.2.1048**
  - `+` `ssOnNonEmptyErrorStr`
  - `-` `SsoHelper`, `SsoHttpServerCallBackCompletionHandler`, `SsoRequestHandler`
- **10.0.2.1048 → 10.0.3.1076**
  - `+` `ssory`
  - `-` `SSOThread`, `ssOnNonEmptyErrorStr`, `ssociatedValueTypetSgz_Xx`
- **10.0.3.1076 → 10.0.4.1082**
  - `+` `SsoAccessToken`, `SsoHelper`, `SsoTokenResult`

## crypto

**8.5.0.686 baseline (112)**: AES-128-CBC, AES-128-CBC-HMAC-SHA, AES-128-CFB, AES-128-CTR, AES-128-ECB, AES-128-OCB, AES-128-OFB, AES-128-XTS, AES-192-CBC, AES-192-CBC-HMAC-SHA, AES-192-CFB, AES-192-CTR, AES-192-ECB, AES-192-OCB, AES-192-OFB, AES-256-CBC, AES-256-CBC-HMAC-SHA, AES-256-CFB, AES-256-CTR, AES-256-ECB, AES-256-OCB, AES-256-OFB, AES-256-XTS, AES128, AES128_Part, AES192, AES256, AES_128_CBC_SHA, AES_128_CCM_, AES_128_CCM_SHA, AES_128_GCM_SHA, AES_256_CBC_SHA, AES_256_GCM_SHA, OpenSSL 1.1.1p  21 Jun 2022, PEK_Desc, PEK_Failure, PEK_Passphrase_Label, PKCS#1, PKCS#12, PKCS#3, PKCS1, PKCS12, PKCS5, PKCS7, PKCS8, PKCS82, RSA_OAEP, SHA-256, SHA-512, SHA1, SHA256, SHA512, Sha1, aes-128-cbc, aes-128-cbc-hmac-sha, aes-128-ccm, aes-128-cfb, aes-128-ctr, aes-128-ecb, aes-128-gcm, aes-128-ocb, aes-128-ofb, aes-128-xts, aes-192-cbc, aes-192-cbc-hmac-sha, aes-192-ccm, aes-192-cfb, aes-192-ctr, aes-192-ecb, aes-192-gcm, aes-192-ocb, aes-192-ofb, aes-256-cbc, aes-256-cbc-hmac-sha, aes-256-ccm, aes-256-cfb, aes-256-ctr, aes-256-ecb, aes-256-gcm, aes-256-ocb, aes-256-ofb, aes-256-xts, aes128, aes128-CCM, aes128-GCM, aes128-wrap, aes128-wrap-pad, aes192, aes192-CCM, aes192-GCM, aes192-wrap, aes192-wrap-pad, aes256, aes256-CCM, aes256-GCM, aes256-wrap, aes256-wrap-pad, curl 7.65.3, libcurl/7.65.3, pkcs1, pkcs12, pkcs3, pkcs5, pkcs7, pkcs8, pkcs9, rsa_oaep, sha-256, sha-512, sha1, sha256, sha512

- **8.5.0.694 → 9.0.0.742**
  - `+` `PEK`, `PEKCodingKeys`, `PEKMessage`, `PEKRequirement`, `PekRequiredCodingKeys`, `PekValueCodingKeys`, `pekRequired`, `pekRequirement`, `pekString`, `pekValue`
- **9.0.0.748 → 9.0.0.750**
  - `+` `peKey`
- **9.0.0.750 → 9.0.1.764**
  - `+` `AES-128-CBC-SHA`, `AES-256-CBC-SHA`, `AES128-CBC-SHA`, `AES128-CCM`, `AES128-GCM-SHA`, `AES128-SHA`, `AES128_CM_SHA`, `AES256-CBC-SHA`, `AES256-CCM`, `AES256-GCM-SHA`, `AES256-SHA`, `AES_128_CCM`, `AES_128_GCM`, `AES_256_CCM`, `AES_256_CCM_`, `AES_256_GCM`, `OpenSSL 1.1.1w  11 Sep 2023`, `SHA-1`, `curl 8.4.0`, `libcurl/8.4.0`, `pkcs11`
- **9.0.1.768 → 9.0.1.778**
  - `+` `Pek`, `SQLite format 3`, `sqlite3_extension_init`, `sqlite3_get_table`, `sqlite3_open`
- **9.0.1.778 → 9.0.2.784**
  - `+` `sqlite12SqliteClientE`
- **9.0.2.806 → 9.1.0.818**
  - `+` `AES-128-CBC-CTS`, `AES-128-CCM`, `AES-128-GCM`, `AES-128-GCM-SIV`, `AES-128-SIV`, `AES-128-WRAP`, `AES-128-WRAP-INV`, `AES-128-WRAP-PAD`, `AES-128-WRAP-PAD-INV`, `AES-192-CBC-CTS`, `AES-192-CCM`, `AES-192-GCM`, `AES-192-GCM-SIV`, `AES-192-SIV`, `AES-192-WRAP`, `AES-192-WRAP-INV`, `AES-192-WRAP-PAD`, `AES-192-WRAP-PAD-INV`, `AES-256-CBC-CTS`, `AES-256-CCM`, `AES-256-GCM`, `AES-256-GCM-SIV`, `AES-256-SIV`, `AES-256-WRAP`, `AES-256-WRAP-INV`, `AES-256-WRAP-PAD`, `AES-256-WRAP-PAD-INV`, `AES128-WRAP`, `AES128-WRAP-INV`, `AES128-WRAP-PAD`, `AES128-WRAP-PAD-INV`, `AES192-WRAP`, `AES192-WRAP-INV`, `AES192-WRAP-PAD`, `AES192-WRAP-PAD-INV`, `AES256-WRAP`, `AES256-WRAP-INV`, `AES256-WRAP-PAD`, `AES256-WRAP-PAD-INV`, `AES_128_GCM_AEAD_AES_`, `AES_256_GCM_AEAD_AES_`, `OpenSSL 3.3.2 3 Sep 2024`, `PKCS3`, `aes-128-siv`, `aes-192-siv`, `aes-256-siv`, `curl 8.9.1`, `libcurl/8.9.1`, `pkcs82`
  - `-` `OpenSSL 1.1.1w  11 Sep 2023`, `curl 8.4.0`, `libcurl/8.4.0`
- **9.2.1.860 → 9.2.2.878**
  - `+` `OpenSSL 3.4.0 22 Oct 2024`
  - `-` `OpenSSL 3.3.2 3 Sep 2024`
- **9.2.2.898 → 10.0.0.1030**
  - `+` `PEKLogin`, `PEKLoginView`, `PEKLoginWindowController`, `pek`, `pekLoginWindowController`, `pek_group`
- **10.0.1.1038 → 10.0.2.1048**
  - `+` `OpenSSL 3.4.5 7 Apr 2026`, `curl 8.15.0`, `libcurl/8.15.0`, `sqlite12SqliteClientEE`, `sqlite12SqliteClientEEEE`, `sqlite12SqliteClientEENS_9allocatorIS7_EES6_EE`, `sqlite3_close`, `sqlite3_column_int64`, `sqlite3_finalize`, `sqlite3_prepare_v2`, `sqlite3_step`
  - `-` `OpenSSL 3.4.0 22 Oct 2024`, `curl 8.9.1`, `libcurl/8.9.1`
- **10.0.2.1048 → 10.0.3.1076**
  - `+` `PEKController`, `PEKForBzserv`, `PekTF`, `PekTFLabel`, `pekTF`, `pekTFLabel`, `pek_flag`, `sqlite12SqliteClientEES6_EE`
  - `-` `sqlite12SqliteClientEENS_9allocatorIS7_EES6_EE`

## xml_attrs

**8.5.0.686 baseline (22)**: bz_auth_token, bz_cvt, bz_cvt_podmember, bzcaurl, bzchk, bzdonefilename, bzduplicates_size, bzfname, bzgeo, bzgeoloc, bzgeoloc_status, bzlicense, bzlicense_status, bzlicensed_prob_start, bzlogin, bzmax_verifymounts, bzmergeblock, bzserv_read_prob, bzstorageid, bzui_locale, bzurl, bzvolumeid_prob


## form_fields

**8.5.0.686 baseline (12)**: browserfavorites, docs, email, financial, music, pictures, presentations, spreadsheets, unknown, usercustom01, video, zips


## source_files

**8.5.0.686 baseline (382)**: AVPlayerHelper.swift, App.swift, AppDelegate.swift, AppSettings.swift, AppSettingsView.swift, AppView.swift, BottomAppView.swift, BucketIterator.swift, BzAffiliateCodeFinder.mm, BzClientVersionManager.cpp, BzFile.cpp, BzHttp.cpp, BzInfoManager.cpp, BzInstallDirUtils.cpp, BzLockedFile.cpp, BzStatsHelper.cpp, BzSystem.cpp, BzUiUtil.cpp, BzUpsellHistory.cpp, Calendar.swift, CircleButtonStyle.swift, Clocks.swift, CloudLogoMovieView.swift, Context.swift, Date.swift, DebugReducer.swift, Dependency.swift, DependencyValues.swift, Deprecations.swift, EVHUpsellView.swift, EasterEggView.swift, ExclusionSettings.swift, ExclusionSettingsView.swift, Extensions.swift, FileScanClient.swift, FileScanProgress.swift, FileScanProgressView.swift, FireAndForget.swift, FocusableTextField.swift, IBSProgress.swift, IBSProgressView.swift, IDDList.swift, InputFieldView.swift, KeyPath.swift, Locale.swift, MainQueue.swift, MainRunLoop.swift, MiddleLeftView.swift, MiddleRightView.swift, Model.swift, NSSliderView.swift, OpenURL.swift, PerformanceSettings.swift, PerformanceView.swift, PrivateKey.swift, PrivateKeyView.swift, ReducerProtocol.swift, RenameHardDrive.swift, RenameHardDriveView.swift, ReportSettings.swift, ReportSettingsView.swift, RestoreView.swift, ScheduleSettings.swift, ScheduleSettingsView.swift, SecuritySettings.swift, SecuritySettingsView.swift, SendLogsController.swift, Settings.swift, SettingsClient.swift, SettingsView.swift, TableScrollView.swift, TableView.swift, TableViewCell.swift, TestStore.swift, TimeZone.swift, TopAppView.swift, URLSession.swift, UUID.swift, ViewStore.swift, WiFiAccessPointBlockedView.swift, WiFiAccessPointPicker.swift, WiFiAccessPointPickerView.swift, WiFiScanClient.swift, WithDependencies.swift, WithRandomNumberGenerator.swift, a_bitstr.c, a_d2i_fp.c, a_digest.c, a_dup.c, a_i2d_fp.c, a_int.c, a_mbstr.c, a_object.c, a_sign.c, a_strex.c, a_strnid.c, a_time.c, a_verify.c, ameth_lib.c, asn1_gen.c, asn1_lib.c, asn_mime.c, asn_moid.c, asn_mstbl.c, asn_pack.c, async.c, async_posix.c, async_wait.c, b_addr.c, b_print.c, b_sock.c, b_sock2.c, bf_buff.c, bio_asn1.c, bio_b64.c, bio_enc.c, bio_lib.c, bio_meth.c, bio_ndef.c, bn_add.c, bn_blind.c, bn_ctx.c, bn_div.c, bn_exp.c, bn_exp2.c, bn_gcd.c, bn_gf2m.c, bn_intern.c, bn_lib.c, bn_mod.c, bn_mont.c, bn_prime.c, bn_print.c, bn_rand.c, bn_recp.c, bn_shift.c, bn_sqrt.c, bss_file.c, bss_mem.c, buffer.c, bzserv.cpp, bztransmit.cpp, cmac.c, cmeth_lib.c, cms_asn1.c, cms_att.c, cms_dd.c, cms_enc.c, cms_env.c, cms_io.c, cms_kari.c, cms_lib.c, cms_pwri.c, cms_sd.c, conf_api.c, conf_def.c, conf_lib.c, conf_mod.c, conf_ssl.c, ct_b64.c, ct_log.c, ct_oct.c, ct_sct.c, ct_sct_ctx.c, ct_vfy.c, ct_x509v3.c, d2i_pr.c, dh_ameth.c, dh_asn1.c, dh_check.c, dh_gen.c, dh_kdf.c, dh_key.c, dh_lib.c, dh_pmeth.c, dh_rfc7919.c, digest.c, drbg_lib.c, dsa_ameth.c, dsa_asn1.c, dsa_gen.c, dsa_lib.c, dsa_ossl.c, dsa_pmeth.c, dso_dlfcn.c, dso_lib.c, e_aes.c, e_aria.c, e_camellia.c, e_chacha20_poly1305.c, e_des3.c, e_rc2.c, ec2_oct.c, ec2_smpl.c, ec_ameth.c, ec_asn1.c, ec_check.c, ec_curve.c, ec_key.c, ec_kmeth.c, ec_lib.c, ec_mult.c, ec_oct.c, ec_pmeth.c, ec_print.c, ecdh_ossl.c, ecdsa_ossl.c, ecdsa_sign.c, ecdsa_vrf.c, eck_prn.c, ecp_mont.c, ecp_nist.c, ecp_oct.c, ecp_smpl.c, ecx_meth.c, encode.c, eng_cnf.c, eng_ctrl.c, eng_dyn.c, eng_fat.c, eng_init.c, eng_lib.c, eng_list.c, eng_pkey.c, eng_table.c, err.c, evp_asn1.c, evp_cnf.c, evp_enc.c, evp_key.c, evp_lib.c, evp_pbe.c, evp_pkey.c, ex_data.c, f_int.c, f_string.c, gcm128.c, hkdf.c, hm_pmeth.c, hmac.c, i2d_pr.c, init.c, lhash.c, loader_file.c, m_sigver.c, mem_sec.c, nghttp2_frame.c, nghttp2_hd.c, nghttp2_helper.c, nghttp2_http.c, nghttp2_map.c, nghttp2_outbound_item.c, nghttp2_pq.c, nghttp2_rcbuf.c, nghttp2_session.c, nghttp2_stream.c, nghttp2_submit.c, o_names.c, o_str.c, obj_dat.c, obj_lib.c, obj_xref.c, ocb128.c, ocsp_ht.c, os_version_check.c, p12_add.c, p12_crpt.c, p12_decr.c, p12_key.c, p12_kiss.c, p12_mutl.c, p12_p8e.c, p12_sbag.c, p12_utl.c, p5_crpt.c, p5_crpt2.c, p5_pbe.c, p5_pbev2.c, p5_scrypt.c, p_lib.c, p_sign.c, p_verify.c, pbe_scrypt.c, pcy_cache.c, pcy_data.c, pcy_node.c, pcy_tree.c, pem_lib.c, pem_oth.c, pem_pk8.c, pem_pkey.c, pk7_attr.c, pk7_doit.c, pk7_lib.c, pmeth_fn.c, pmeth_gn.c, pmeth_lib.c, poly1305_pmeth.c, rand_lib.c, resource_bundle_accessor.swift, rsa_ameth.c, rsa_chk.c, rsa_crpt.c, rsa_gen.c, rsa_lib.c, rsa_mp.c, rsa_none.c, rsa_oaep.c, rsa_ossl.c, rsa_pk1.c, rsa_pmeth.c, rsa_pss.c, rsa_saos.c, rsa_sign.c, rsa_ssl.c, rsa_x931.c, scrypt.c, sectransp.c, siphash_pmeth.c, sm2_crypt.c, sm2_pmeth.c, sm2_sign.c, stack.c, store_init.c, store_lib.c, store_register.c, t_pkey.c, t_x509.c, tasn_dec.c, tasn_enc.c, tasn_fre.c, tasn_new.c, tasn_prn.c, tasn_utl.c, tb_asnmth.c, tb_cipher.c, tb_digest.c, tb_pkmeth.c, threads_pthread.c, tls1_prf.c, ui_lib.c, ui_openssl.c, v3_addr.c, v3_akey.c, v3_alt.c, v3_asid.c, v3_bcons.c, v3_bitst.c, v3_conf.c, v3_cpols.c, v3_crld.c, v3_enum.c, v3_extku.c, v3_ia5.c, v3_info.c, v3_lib.c, v3_ncons.c, v3_ocsp.c, v3_pci.c, v3_pcons.c, v3_pmaps.c, v3_prn.c, v3_purp.c, v3_skey.c, v3_sxnet.c, v3_tlsf.c, v3_utl.c, x509_att.c, x509_cmp.c, x509_lu.c, x509_obj.c, x509_req.c, x509_trs.c, x509_v3.c, x509_vfy.c, x509_vpm.c, x509name.c, x_crl.c, x_int64.c, x_name.c, x_pubkey.c, x_x509.c

- **8.5.0.686 → 8.5.0.694**
  - `+` `Async.swift`, `Bundle.swift`, `Collect.swift`, `Data.swift`, `FileChange.swift`, `FileManager.swift`, `IOService.swift`, `LocalizedKeys.swift`, `LocalizedString.swift`, `NSWorkspace.swift`, `RestoreProgress.swift`, `RestoreProgressClient.swift`, `RestoreProgressView.swift`, `SecurityBookmark.swift`, `String.swift`, `SystemProfiler.swift`, `Testing.swift`, `URL.swift`, `UserDefaultsValue.swift`, `ZSTD.swift`, `divsufsort.c`
- **8.5.0.694 → 9.0.0.742**
  - `+` `AnimationTimer.swift`, `AppFeature.swift`, `AppleEventAction.swift`, `ColumnDrag.swift`, `DuplicateRestoreView.swift`, `EmailValidator.swift`, `ErrorTestClient.swift`, `EyeTextField.swift`, `FocusableTextFieldTest.swift`, `Log4swift.swift`, `LoginClient.swift`, `LoginFeature.swift`, `LoginField.swift`, `LoginView.swift`, `Mock.swift`, `NodeCache.swift`, `NodeExtension.swift`, `PrivateEncryptionFeature.swift`, `PrivateEncryptionView.swift`, `RestoreDestinationFeature.swift`, `RestoreDestinationView.swift`, `RestoreLogFeature.swift`, `RestoreLogView.swift`, `RestoreProgressFeature.swift`, `RestoreProgressListView.swift`, `SelectFilesBottomStatusView.swift`, `SelectFilesClient.swift`, `SelectFilesFeature.swift`, `SelectFilesFileBrowserView.swift`, `SelectFilesToolBarFeature.swift`, `SelectFilesToolBarView.swift`, `SelectFilesView.swift`, `SettingsDebugView.swift`, `SettingsFeature.swift`, `SettingsLogView.swift`, `SettingsRestoreView.swift`
- **9.0.0.748 → 9.0.0.750**
  - `+` `AsyncHelpers.swift`, `Cancellation.swift`, `CellModel.swift`, `Dismiss.swift`, `EVHUpsell.swift`, `File.swift`, `ForEachReducer.swift`, `IfCaseLetReducer.swift`, `IfLetReducer.swift`, `InputField.swift`, `NavigationID.swift`, `NavigationStackStore.swift`, `PresentationReducer.swift`, `Reducer.swift`, `Restore.swift`, `StackIDGenerator.swift`, `StackReducer.swift`, `Store.swift`, `SwitchStore.swift`
  - `-` `DebugReducer.swift`, `ReducerProtocol.swift`
- **9.0.0.750 → 9.0.1.764**
  - `+` `BigSur.swift`, `BzEx.cpp`, `CasePathable.swift`, `Translations.swift`, `UpdateController.swift`, `by_dir.c`, `by_file.c`, `bzfilelist.cpp`, `comp_lib.c`, `ct_policy.c`, `d1_lib.c`, `d1_msg.c`, `d1_srtp.c`, `extensions.c`, `extensions_clnt.c`, `extensions_cust.c`, `extensions_srvr.c`, `ocsp_cl.c`, `ocsp_ext.c`, `ocsp_lib.c`, `ocsp_vfy.c`, `openssl.c`, `packet.c`, `pem_info.c`, `pointfree.swift`, `pqueue.c`, `rec_layer_d1.c`, `rec_layer_s3.c`, `s3_enc.c`, `s3_lib.c`, `s3_msg.c`, `srp_lib.c`, `srp_vfy.c`, `ssl3_buffer.c`, `ssl3_record.c`, `ssl3_record_tls13.c`, `ssl_asn1.c`, `ssl_cert.c`, `ssl_ciph.c`, `ssl_conf.c`, `ssl_init.c`, `ssl_lib.c`, `ssl_mcnf.c`, `ssl_rsa.c`, `ssl_sess.c`, `statem.c`, `statem_clnt.c`, `statem_dtls.c`, `statem_lib.c`, `statem_srvr.c`, `t1_enc.c`, `t1_lib.c`, `tls13_enc.c`, `tls_srp.c`, `txt_db.c`, `x_info.c`, `x_pkey.c`
- **9.0.1.764 → 9.0.1.768**
  - `+` `LocationManager.swift`, `NotificationController.swift`
- **9.0.1.768 → 9.0.1.778**
  - `+` `ApiB2CreateSession.cpp`, `ApiB2PresentCredentials.cpp`, `ApiBase.cpp`, `ApiBaseMultiTransfer.cpp`, `ApiDownloadB1FilesFromVault.cpp`, `ApiListB1Computers.cpp`, `ApiUserB1BuildFileTree.cpp`, `AsyncProcessorWorkerThread.cpp`, `BackendApi.cpp`, `BackendApiObjC.mm`, `BackendSession.cpp`, `BzOpenSSL.cpp`, `ConfigDownloadCandidateList.cpp`, `ConfigDownloadFiles.cpp`, `ConfigLog.cpp`, `ConfigManager.cpp`, `ConfigProfile.cpp`, `ConfigRestore.cpp`, `ConfigTrace.cpp`, `ConfigUserInterface.cpp`, `ConfigUserInterfaceSectionWindows.cpp`, `FileUtils.cpp`, `JsonUtils.cpp`, `ResponseApiB2AuthorizeAccount.cpp`, `ResponseApiB2CreateSession.cpp`, `ResponseApiB2PresentCredentials.cpp`, `ResponseApiBase.cpp`, `ResponseApiDownloadB1FilesFromVault.cpp`, `ResponseApiListB1Computers.cpp`, `ResponseApiUserB1BuildFileTree_AssignRestoreIdCreateCandidateList.cpp`, `ResponseApiUserB1BuildFileTree_FileInfo.cpp`, `ResponseApiUserB1BuildFileTree_FoldersAndFiles.cpp`, `ResponseApiUserB1BuildFileTree_LoadTree.cpp`, `ResponseApiUserB1BuildFileTree_SearchFiles.cpp`, `ResponseApiUserB1BuildFileTree_UpdateFileSystemObjects.cpp`, `RestoreLocalizedString.swift`, `RestoreProcessor.cpp`, `RestoreProcessorAction.cpp`, `RestoreProcessorDownloadFileChunkInfo.cpp`, `RestoreProcessorDownloadFileInfo.cpp`, `RestoreProcessorDownloadFileList.cpp`, `RestoreProcessorDownloadFileManager.cpp`, `RestoreProcessorDownloadHunk.cpp`, `RestoreProcessorError.cpp`, `RestoreProcessorMap.cpp`, `RestoreProcessorRetry.cpp`, `RestoreProcessorSessionInfo.cpp`, `RestoreProcessorSummaryInfo.cpp`, `RestoreProcessorZipArchive.cpp`, `SettingsTracingView.swift`, `SignInHelper.cpp`, `SqliteRestoreHandler.cpp`, `SqliteRestoreHandlerHunks.cpp`, `SqliteRestoreHandlerInitialization.cpp`, `StringUtils.cpp`, `TraceUtils.cpp`, `UStringApple.mm`, `ZipUtils.cpp`, `os_unix.c`
  - `-` `File.swift`, `LocalizedString.swift`, `SettingsDebugView.swift`, `bzfilelist.cpp`
- **9.0.1.778 → 9.0.2.784**
  - `+` `FilesystemLocation.cpp`, `MountPointApple.mm`, `RestoreIssueAlert.swift`, `RestoreIssueAlertView.swift`, `SqliteClient.cpp`, `SqliteRestoreHandlerStatus.cpp`, `StorageUtils.cpp`, `SysInfoApple.mm`, `UString.cpp`, `bzfilelist.cpp`
  - `-` `KeyPath.swift`
- **9.0.2.784 → 9.0.2.790**
  - `+` `KeyPath.swift`, `hzX.c`
- **9.0.2.790 → 9.0.2.802**
  - `-` `KeyPath.swift`
- **9.0.2.806 → 9.1.0.818**
  - `+` `BZEventAction.swift`, `BzIntroductionController.mm`, `CurlEasy.cpp`, `CurlEasyErrorCondition.cpp`, `InstallerUtils.cpp`, `InstallerUtilsImplementation.cpp`, `KeyPath.swift`, `LoginViewController.swift`, `RestoreProcessorDownloadHunkManager.cpp`, `SqliteStatement.cpp`, `Stopwatch.cpp`, `VariantFunctionApple.mm`, `arch.c`, `argon2.c`, `asymcipher.c`, `bf_prefix.c`, `bf_readbuff.c`, `bio_addr.c`, `bio_print.c`, `bio_sock.c`, `bio_sock2.c`, `blake2_mac_impl.c`, `blake2_prov.c`, `bn_conv.c`, `bn_rsa_fips186_4.c`, `bss_conn.c`, `bss_core.c`, `bss_dgram.c`, `bss_dgram_pair.c`, `bss_sock.c`, `by_store.c`, `cc_newreno.c`, `cipher_aes.c`, `cipher_aes_ccm.c`, `cipher_aes_gcm.c`, `cipher_aes_gcm_siv.c`, `cipher_aes_gcm_siv_hw.c`, `cipher_aes_hw.c`, `cipher_aes_ocb.c`, `cipher_aes_siv.c`, `cipher_aes_wrp.c`, `cipher_aes_xts.c`, `cipher_aria.c`, `cipher_aria_ccm.c`, `cipher_aria_gcm.c`, `cipher_aria_hw.c`, `cipher_camellia.c`, `cipher_camellia_hw.c`, `cipher_chacha20.c`, `cipher_chacha20_poly1305.c`, `cipher_null.c`, `cipher_sm4.c`, `cipher_sm4_ccm.c`, `cipher_sm4_gcm.c`, `cipher_sm4_xts.c`, `cipher_tdes_common.c`, `cipher_tdes_wrap.c`, `ciphercommon.c`, `ciphercommon_block.c`, `ciphercommon_ccm.c`, `ciphercommon_gcm.c`, `cmac_prov.c`, `cmp_util.c`, `context.c`, `core_algorithm.c`, `core_fetch.c`, `core_namemap.c`, `crngt.c`, `ctrl_params_translate.c`, `decode_der2key.c`, `decode_epki2pki.c`, `decode_msblob2key.c`, `decode_pem2der.c`, `decode_pvk2key.c`, `decode_spki2typespki.c`, `decoder_lib.c`, `decoder_meth.c`, `decoder_pkey.c`, `defn_cache.c`, `der_rsa_key.c`, `deterministic_nonce.c`, `dh_backend.c`, `dh_ctrl.c`, `dh_exch.c`, `dh_group_params.c`, `dh_kmgmt.c`, `digestcommon.c`, `drbg.c`, `drbg_ctr.c`, `drbg_hash.c`, `drbg_hmac.c`, `dsa_backend.c`, `dsa_check.c`, `dsa_ctrl.c`, `dsa_kmgmt.c`, `dsa_sig.c`, `dsa_sign.c`, `dtls_meth.c`, `ec_backend.c`, `ec_ctrl.c`, `ec_kem.c`, `ec_kmgmt.c`, `ecdh_exch.c`, `ecdsa_sig.c`, `ecx_backend.c`, `ecx_exch.c`, `ecx_kem.c`, `ecx_key.c`, `ecx_kmgmt.c`, `eddsa_sig.c`, `encode_key2any.c`, `encode_key2blob.c`, `encode_key2ms.c`, `encode_key2text.c`, `encoder_lib.c`, `encoder_meth.c`, `encoder_pkey.c`, `endecoder_common.c`, `err_blocks.c`, `err_prn.c`, `evp_fetch.c`, `evp_rand.c`, `evp_utils.c`, `exchange.c`, `ffc_params.c`, `ffc_params_generate.c`, `ffc_params_validate.c`, `file_store.c`, `file_store_any2obj.c`, `gmac_prov.c`, `hmac_prov.c`, `hmacdrbg_kdf.c`, `hpke_util.c`, `http_client.c`, `http_lib.c`, `i2d_evp.c`, `initthread.c`, `internal.c`, `json_enc.c`, `kbkdf.c`, `kdf_exch.c`, `kdf_legacy_kmgmt.c`, `kdf_lib.c`, `kdf_meth.c`, `kem.c`, `keymgmt_lib.c`, `keymgmt_meth.c`, `kmac_prov.c`, `krb5kdf.c`, `mac_legacy_kmgmt.c`, `mac_legacy_sig.c`, `mac_lib.c`, `mac_meth.c`, `md5_prov.c`, `md5_sha1_prov.c`, `null_prov.c`, `ossl_core_bio.c`, `p12_asn.c`, `p12_init.c`, `p_legacy.c`, `param_build.c`, `param_build_set.c`, `params.c`, `params_dup.c`, `params_from_text.c`, `passphrase.c`, `pbkdf2.c`, `pem_all.c`, `pk7_asn1.c`, `pkcs12kdf.c`, `pmeth_check.c`, `poly1305_prov.c`, `property.c`, `property_parse.c`, `property_string.c`, `prov_seed.c`, `provider.c`, `provider_child.c`, `provider_conf.c`, `provider_core.c`, `provider_ctx.c`, `provider_util.c`, `pvkfmt.c`, `qlog.c`, `quic_ackm.c`, `quic_cfq.c`, `quic_channel.c`, `quic_demux.c`, `quic_engine.c`, `quic_impl.c`, `quic_lcidm.c`, `quic_port.c`, `quic_record_rx.c`, `quic_record_shared.c`, `quic_record_tx.c`, `quic_rstream.c`, `quic_rx_depack.c`, `quic_sf_list.c`, `quic_srtm.c`, `quic_sstream.c`, `quic_stream_map.c`, `quic_tls.c`, `quic_txp.c`, `quic_txpim.c`, `quic_types.c`, `quic_wire_pkt.c`, `rand_pool.c`, `ripemd_prov.c`, `rsa_backend.c`, `rsa_enc.c`, `rsa_kem.c`, `rsa_kmgmt.c`, `rsa_sig.c`, `rsa_sp800_56b_check.c`, `rsa_sp800_56b_gen.c`, `securitycheck.c`, `seed_src.c`, `self_test_core.c`, `sha2_prov.c`, `sha3_prov.c`, `signature.c`, `siphash_prov.c`, `siv128.c`, `sm2_enc.c`, `sm2_key.c`, `sm2_sig.c`, `sm3_prov.c`, `sparse_array.c`, `sshkdf.c`, `sskdf.c`, `ssl3_meth.c`, `store_meth.c`, `store_result.c`, `tb_dh.c`, `tb_dsa.c`, `tb_eckey.c`, `tb_rand.c`, `tb_rsa.c`, `test_rng.c`, `thread_posix.c`, `time.c`, `tls13_meth.c`, `tls1_meth.c`, `tls_common.c`, `tls_depr.c`, `tls_pad.c`, `tlsany_meth.c`, `ui_util.c`, `uint_set.c`, `v3_akid.c`, `v3_group_ac.c`, `v3_ind_iss.c`, `v3_ist.c`, `v3_no_ass.c`, `v3_no_rev_avail.c`, `v3_san.c`, `v3_single_use.c`, `v3_skid.c`, `v3_soa_id.c`, `v3_utf8.c`, `x509_set.c`, `x509_trust.c`, `x942kdf.c`, `x_algor.c`, `x_all.c`, `x_req.c`
  - `-` `AppleEventAction.swift`, `hzX.c`, `ssl3_buffer.c`, `ssl3_record.c`, `ssl3_record_tls13.c`
- **9.1.0.818 → 9.1.0.832**
  - `+` `BzDoInstallController.mm`, `SecondFactorWindowController.swift`
  - `-` `BzIntroductionController.mm`, `CurlEasy.cpp`, `CurlEasyErrorCondition.cpp`, `FilesystemLocation.cpp`, `InstallerUtils.cpp`, `MountPointApple.mm`, `SqliteClient.cpp`, `SqliteStatement.cpp`, `Stopwatch.cpp`, `SysInfoApple.mm`, `UString.cpp`, `UStringApple.mm`, `VariantFunctionApple.mm`
- **9.1.0.832 → 9.2.0.836**
  - `+` `EndOfLife.swift`
- **9.2.1.852 → 9.2.1.860**
  - `+` `Assert.swift`, `BzAuthType.c`, `RefreshDriveListController.swift`
  - `-` `KeyPath.swift`
- **9.2.1.860 → 9.2.2.878**
  - `+` `ApiUploadRestoreStats.cpp`, `BzInheritXmlResult.c`, `CurlEasy.cpp`, `InstallerNetUtils.cpp`, `VariantFunctionApple.mm`, `cipher_blowfish.c`, `cipher_cast5.c`, `cipher_des.c`, `cipher_idea.c`, `cipher_rc2.c`, `cipher_rc4.c`, `cipher_rc4_hmac_md5.c`, `cipher_seed.c`, `comp_methods.c`, `hashtable.c`, `indicator_core.c`, `md4_prov.c`, `mdc2_prov.c`, `pbkdf1.c`, `pvkkdf.c`, `v3_ac_tgt.c`, `v3_battcons.c`, `v3_genn.c`, `v3_usernotice.c`, `wp_prov.c`, `x509_acert.c`, `x509rset.c`, `x_attrib.c`
  - `-` `RestoreProcessorDownloadFileChunkInfo.cpp`, `RestoreProcessorDownloadFileInfo.cpp`, `RestoreProcessorDownloadFileList.cpp`, `RestoreProcessorSummaryInfo.cpp`, `crngt.c`, `ssl_init.c`
- **9.2.2.898 → 10.0.0.1030**
  - `+` `ActionCommand.cpp`, `B2CredentialsResponseList.cpp`, `B2Session.cpp`, `B2SessionErrorCondition.cpp`, `BackupActions.cpp`, `BackupStatus.cpp`, `BzFastFileReader.cpp`, `BzInheritWindowController.mm`, `BzUtilsErrorCondition.cpp`, `Configuration.cpp`, `ConfigureCommand.cpp`, `CurlEasyErrorCondition.cpp`, `File.cpp`, `FilePosix.cpp`, `FilepathPosix.cpp`, `IBSRequest.cpp`, `MountPointApple.mm`, `NLJsonUtils.cpp`, `NetErrorCondition.cpp`, `PEKLoginView.swift`, `PEKLoginWindowController.swift`, `PugiXMLUtils.cpp`, `ResourcesPosix.cpp`, `SqliteClient.cpp`, `SqliteStatement.cpp`, `SsoHelper.cpp`, `SsoRequestHandler.cpp`, `Stopwatch.cpp`, `SysInfo.cpp`, `SysInfoApple.mm`, `SystemErrorCondition.cpp`, `T.c`, `Time.cpp`, `UString.cpp`, `UStringApple.mm`, `pugixml.cpp`
  - `-` `Assert.swift`, `Context.swift`, `Date.swift`, `FireAndForget.swift`, `InputField.swift`, `MainQueue.swift`, `MainRunLoop.swift`, `OpenURL.swift`, `URLSession.swift`, `UUID.swift`, `ViewStore.swift`, `WithRandomNumberGenerator.swift`
- **10.0.0.1030 → 10.0.1.1038**
  - `+` `BzDoneLines.cpp`, `BzDoneUtils.cpp`, `BzHashUtils.cpp`, `BzLog.cpp`, `BzTransmitCompression.cpp`, `BzTransmitToFix.cpp`, `BzTransmitUtils.cpp`, `DoBackupPass.cpp`, `HttpPost.cpp`, `IsSuspendedHGUID.cpp`, `LargeFiles.cpp`, `PodParcel.cpp`, `RunAsyncBackupPass.cpp`, `SafetyFreezeHealing.cpp`, `SkippedFiles.cpp`, `ToDoUtils.cpp`, `TransmitBzDone.cpp`, `TransmitLargeFile.cpp`
  - `-` `BzInheritXmlResult.c`, `BzStatsHelper.cpp`, `ResourcesPosix.cpp`, `Stopwatch.cpp`, `Time.cpp`, `divsufsort.c`
- **10.0.1.1038 → 10.0.2.1048**
  - `+` `BackupPass.cpp`, `BzCombCreationTracker.cpp`, `BzCombInventory.cpp`, `BzReportsLog.cpp`, `BzUtil.cpp`, `BzVolumeInfoApple.mm`, `IpcLockApple.cpp`, `RemainingBackup.cpp`, `TotalBackup.cpp`
  - `-` `B2CredentialsResponseList.cpp`, `B2SessionErrorCondition.cpp`, `BzEx.cpp`, `BzInstallDirUtils.cpp`, `BzLockedFile.cpp`, `BzLog.cpp`, `BzUtilsErrorCondition.cpp`, `CurlEasyErrorCondition.cpp`, `MountPointApple.mm`, `NetErrorCondition.cpp`, `SqliteStatement.cpp`, `SsoHelper.cpp`, `SsoRequestHandler.cpp`, `SysInfo.cpp`, `SysInfoApple.mm`, `SystemErrorCondition.cpp`, `UString.cpp`, `UStringApple.mm`
- **10.0.2.1048 → 10.0.3.1076**
  - `+` `Alert.swift`, `AppStorageKey.swift`, `AppStorageKeyPathKey.swift`, `Assert.swift`, `Bind.swift`, `Binding.swift`, `ButtonState.swift`, `BzComb.cpp`, `BzCombInstance.cpp`, `BzFileApple.mm`, `BzFullDiskAccessApple.mm`, `BzmfUtils.cpp`, `CaseReducer.swift`, `ConfirmationDialog.swift`, `Context.swift`, `Date.swift`, `DependencyKeyWritingReducer.swift`, `DispatchQueue.swift`, `Environment.swift`, `ErrorMechanism.swift`, `FileStorageKey.swift`, `FireAndForget.swift`, `FrozenPEKController.swift`, `FullScreenCover.swift`, `InMemoryKey.swift`, `IpcLock.cpp`, `IssueReporter.swift`, `MainQueue.swift`, `MainRunLoop.swift`, `NamedMutex.cpp`, `NavigationDestination.swift`, `NavigationLink.swift`, `NotificationCenter.swift`, `Observation.swift`, `ObservationStateRegistrar.swift`, `Observe.swift`, `OpenURL.swift`, `PerceptionTracking.swift`, `Popover.swift`, `PresentationModifier.swift`, `ProcessPosix.cpp`, `RootStore.swift`, `Shared.swift`, `SharedChangeTracking.swift`, `SharedReader.swift`, `Sheet.swift`, `TestScheduler.swift`, `UIBinding.swift`, `UINavigationPath.swift`, `UITransaction.swift`, `URLSession.swift`, `UUID.swift`, `UnimplementedClock.swift`, `UnimplementedScheduler.swift`, `ValueReference.swift`, `WithExpectedIssue.swift`, `WithIssueContext.swift`, `WithPerceptionTracking.swift`, `WithRandomNumberGenerator.swift`, `XCTest.swift`, `XCTestSupport.swift`, `bzcli.cpp`
  - `-` `NavigationStackStore.swift`
- **10.0.3.1076 → 10.0.4.1082**
  - `+` `ActionSheet.swift`, `Animation.swift`, `BodyCount.swift`, `CasePaths.swift`, `Core.swift`, `Effect.swift`, `FileHandle.swift`, `ForEachStore.swift`, `IDDKeyPress.swift`, `IfLetUIKit.swift`, `ImageButton.swift`, `Int.swift`, `LegacyAlert.swift`, `Logger.swift`, `MountPointApple.mm`, `MouseInsideModifier.swift`, `NSTableColumn.swift`, `NavigationLinkStore.swift`, `NavigationStackStore.swift`, `Perceptions.swift`, `PickerView.swift`, `ReadLines.swift`, `Reference.swift`, `SearchFocusTextField.swift`, `SearchTextField.swift`, `SharedChangeTracker.swift`, `SharedContinuations.swift`, `SharedKey.swift`, `SharedReaderKey.swift`, `Spinner.swift`, `SpinnerV0.swift`, `SpinnerV2.swift`, `SsoHelper.cpp`, `State.swift`, `SwiftUIStateSharing.swift`, `TableViewCoordinator.swift`, `ViewStore.swift`, `Window.swift`, `WithViewStore.swift`
  - `-` `AnimationTimer.swift`, `Binding.swift`, `Collect.swift`, `EmailValidator.swift`, `EyeTextField.swift`, `Log4swift.swift`, `NSWorkspace.swift`, `ObservationStateRegistrar.swift`, `RootStore.swift`, `SharedChangeTracking.swift`, `SharedReader.swift`, `UIBinding.swift`, `ValueReference.swift`
