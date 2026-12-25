# Built by packaging/build.sh, which compiles first and passes the staged tree and its file list.
%global debug_package %{nil}
%global _build_id_links none

Name:       perch
Version:    %{perch_version}
Release:    1%{?dist}
Summary:    Light system monitor for the GNOME top bar
License:    GPL-3.0-or-later
Packager:   Perch developers <perch@localhost>
Requires:   gnome-shell >= 45
Requires:   hicolor-icon-theme
# What the window starts perch-admin with.
Requires:   /usr/bin/pkexec

%description
CPU, memory, disk and network in the GNOME top bar, with a window to find
and stop processes that are running but not used.

%install
cp -a %{stage}/. %{buildroot}/

%posttrans -f %{restart_script}

%files -f %{filelist}
%defattr(-,root,root,-)
