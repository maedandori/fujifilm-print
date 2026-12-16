param([string]$Source='')
$ErrorActionPreference='Stop'
if(-not $Source){
 $Source=[IO.File]::ReadAllText((Join-Path $PSScriptRoot 'export-excel-pdf.ps1'),[Text.Encoding]::UTF8)
}
$tokens=$null;$errors=$null
$ast=[System.Management.Automation.Language.Parser]::ParseInput($Source,[ref]$tokens,[ref]$errors)
if($errors.Count -ne 0){throw ($errors | Out-String)}
$fn=$ast.Find({param($node) $node -is [System.Management.Automation.Language.FunctionDefinitionAst] -and $node.Name -eq 'Get-SheetLabelNumber'},$true)
if($null -eq $fn){throw 'Missing production numbering function'}
. ([scriptblock]::Create($fn.Extent.Text))
function Assert-Value($Actual,[string]$Expected){
 if([string]$Actual -cne $Expected){throw "Expected '$Expected', got '$Actual'"}
}
$normal=[pscustomobject]@{isFinal=$false}
$final=[pscustomobject]@{isFinal=$true}
for($page=0;$page -lt 10;$page++){
 for($slot=0;$slot -lt 8;$slot++){
  $card=if($page -eq 9 -and $slot -eq 7){$final}else{$normal}
  $expected=if($slot -eq 0){[string]($page+1)}elseif($page -eq 9 -and $slot -eq 7){'(完)'}else{''}
  Assert-Value (Get-SheetLabelNumber 1 $page $slot $card) $expected
 }
}
Assert-Value (Get-SheetLabelNumber 5 1 0 $final) '6(完)'
Assert-Value (Get-SheetLabelNumber 10 0 0 $normal) '10'
Assert-Value (Get-SheetLabelNumber 10 0 1 $null) ''
Assert-Value (Get-SheetLabelNumber 11 0 0 $normal) '11'
Write-Output 'A4 numbering: 84 assertions passed; no Excel or printer opened.'
